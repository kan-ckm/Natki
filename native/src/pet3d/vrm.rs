// Clean-room glTF 2.0 / VRM 0.x & 1.0 loader using `gltf` and Natki's existing `image` crate.
// Runs off the UI/render thread so loading a 10-30 MB avatar never stalls a frame.

use glam::{Mat4, Quat, Vec2, Vec3, Vec4};
use gltf::accessor::{Accessor, DataType, Dimensions};
use gltf::Gltf;
use image::imageops::FilterType;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

const MAX_TEXTURE_DIM: u32 = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrmVersion {
    V0x,
    V10,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaMode {
    Opaque,
    Mask,
    Blend,
}

#[derive(Clone, Debug)]
pub struct VrmNode {
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

#[derive(Clone, Debug)]
pub struct VrmTexture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct VrmMaterial {
    pub base_color: Vec4,
    pub shade_color: Vec4,
    pub rim_color: Vec3,
    pub base_tex: Option<usize>,
    pub shade_tex: Option<usize>,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub shade_shift: f32,
    pub shade_toony: f32,
    pub rim_power: f32,
    pub rim_strength: f32,
    pub unlit_mix: f32,
    pub render_queue_offset: i32,
}

impl Default for VrmMaterial {
    fn default() -> Self {
        Self {
            base_color: Vec4::ONE,
            shade_color: Vec4::new(0.84, 0.80, 0.84, 1.0),
            rim_color: Vec3::new(0.95, 0.95, 1.0),
            base_tex: None,
            shade_tex: None,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            shade_shift: -0.08,
            shade_toony: 0.72,
            rim_power: 3.0,
            rim_strength: 0.22,
            unlit_mix: 0.0,
            render_queue_offset: 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MorphTargetSparse {
    pub deltas: Vec<(u32, Vec3)>,
}

#[derive(Clone, Debug)]
pub struct VrmPrimitive {
    pub node_index: usize,
    pub mesh_index: usize,
    pub material_index: usize,
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
    pub morph_targets: Vec<MorphTargetSparse>,
    pub skinned: bool,
}

#[derive(Clone, Debug)]
pub struct ExprBind {
    pub node_index: Option<usize>,
    pub mesh_index: Option<usize>,
    pub morph_index: usize,
    pub weight: f32,
}

#[derive(Clone, Debug, Default)]
pub struct VrmExpression {
    pub binds: Vec<ExprBind>,
    pub override_blink: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HumanBone {
    Hips,
    Spine,
    Chest,
    UpperChest,
    Neck,
    Head,
    LeftEye,
    RightEye,
    LeftShoulder,
    LeftUpperArm,
    LeftLowerArm,
    LeftHand,
    RightShoulder,
    RightUpperArm,
    RightLowerArm,
    RightHand,
    LeftUpperLeg,
    LeftLowerLeg,
    LeftFoot,
    RightUpperLeg,
    RightLowerLeg,
    RightFoot,
}

impl HumanBone {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "hips" => Self::Hips,
            "spine" => Self::Spine,
            "chest" => Self::Chest,
            "upperChest" => Self::UpperChest,
            "neck" => Self::Neck,
            "head" => Self::Head,
            "leftEye" => Self::LeftEye,
            "rightEye" => Self::RightEye,
            "leftShoulder" => Self::LeftShoulder,
            "leftUpperArm" => Self::LeftUpperArm,
            "leftLowerArm" => Self::LeftLowerArm,
            "leftHand" => Self::LeftHand,
            "rightShoulder" => Self::RightShoulder,
            "rightUpperArm" => Self::RightUpperArm,
            "rightLowerArm" => Self::RightLowerArm,
            "rightHand" => Self::RightHand,
            "leftUpperLeg" => Self::LeftUpperLeg,
            "leftLowerLeg" => Self::LeftLowerLeg,
            "leftFoot" => Self::LeftFoot,
            "rightUpperLeg" => Self::RightUpperLeg,
            "rightLowerLeg" => Self::RightLowerLeg,
            "rightFoot" => Self::RightFoot,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug)]
pub struct SpringJointSpec {
    pub node: usize,
    pub stiffness: f32,
    pub drag: f32,
    pub gravity_power: f32,
    pub gravity_dir: Vec3,
}

#[derive(Clone, Debug)]
pub struct SpringChainSpec {
    pub joints: Vec<SpringJointSpec>,
}

#[derive(Clone, Debug)]
pub struct VrmModelData {
    pub name: String,
    pub version: VrmVersion,
    pub nodes: Vec<VrmNode>,
    pub roots: Vec<usize>,
    pub skin_joints: Vec<usize>,
    pub inverse_bind_matrices: Vec<Mat4>,
    pub primitives: Vec<VrmPrimitive>,
    pub materials: Vec<VrmMaterial>,
    pub textures: Vec<VrmTexture>,
    pub human_bones: HashMap<HumanBone, usize>,
    pub expressions: HashMap<String, VrmExpression>,
    pub look_at_expression: bool,
    pub springs: Vec<SpringChainSpec>,
    pub min_y: f32,
    pub height: f32,
}

pub fn load_vrm_file(path: &Path) -> Result<VrmModelData, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Could not read VRM file: {e}"))?;
    let fallback_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("VRM Avatar")
        .to_string();
    load_vrm_bytes(&bytes, &fallback_name)
}

pub fn load_vrm_bytes(bytes: &[u8], fallback_name: &str) -> Result<VrmModelData, String> {
    let gltf = Gltf::from_slice(bytes)
        .map_err(|e| format!("Invalid glTF/VRM file: {e}"))?;
    let blob = gltf
        .blob
        .as_deref()
        .ok_or_else(|| "VRM binary chunk is missing.".to_string())?;
    // Parse raw GLB JSON chunk directly so custom VRM 0.x/1.0 extensions aren't dropped by gltf-json.
    let doc_json = parse_glb_json(bytes)?;

    let root_ext = doc_json.get("extensions");
    let (version, name, human_bones, expressions, look_at_expression, springs) =
        if let Some(v1) = root_ext.and_then(|e| e.get("VRMC_vrm")) {
            let name = v1
                .pointer("/meta/name")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(fallback_name)
                .to_string();
            let bones = parse_vrm1_bones(v1);
            let exprs = parse_vrm1_expressions(v1);
            let look_expr = v1
                .pointer("/lookAt/type")
                .and_then(Value::as_str)
                .is_some_and(|t| t == "expression");
            let springs = root_ext
                .and_then(|e| e.get("VRMC_springBone"))
                .map(parse_vrm1_springs)
                .unwrap_or_default();
            (VrmVersion::V10, name, bones, exprs, look_expr, springs)
        } else if let Some(v0) = root_ext.and_then(|e| e.get("VRM")) {
            let name = v0
                .pointer("/meta/title")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(fallback_name)
                .to_string();
            let bones = parse_vrm0_bones(v0);
            let exprs = parse_vrm0_expressions(v0);
            let springs = parse_vrm0_springs(v0);
            (VrmVersion::V0x, name, bones, exprs, false, springs)
        } else {
            return Err("File is not a valid VRM 0.x or VRM 1.0 model.".to_string());
        };

    // Nodes
    let node_count = gltf.nodes().len();
    let mut nodes: Vec<VrmNode> = gltf
        .nodes()
        .map(|n| {
            let (t, r, s) = n.transform().decomposed();
            VrmNode {
                parent: None,
                children: n.children().map(|c| c.index()).collect(),
                translation: Vec3::from(t),
                rotation: Quat::from_xyzw(r[0], r[1], r[2], r[3]).normalize(),
                scale: Vec3::from(s),
            }
        })
        .collect();
    for parent_idx in 0..node_count {
        let kids = nodes[parent_idx].children.clone();
        for k in kids {
            if let Some(child) = nodes.get_mut(k) {
                child.parent = Some(parent_idx);
            }
        }
    }
    let roots: Vec<usize> = (0..node_count).filter(|&i| nodes[i].parent.is_none()).collect();

    // Textures (decode embedded PNG/JPEG/WebP once via Natki's existing `image` crate)
    let mut textures = Vec::new();
    for tex in gltf.textures() {
        let decoded = match tex.source().source() {
            gltf::image::Source::View { view, .. } => {
                let start = view.offset();
                let end = start.saturating_add(view.length());
                if end <= blob.len() {
                    decode_texture(&blob[start..end])
                } else {
                    None
                }
            }
            gltf::image::Source::Uri { .. } => None,
        };
        textures.push(decoded.unwrap_or_else(|| VrmTexture {
            width: 1,
            height: 1,
            rgba: vec![255, 255, 255, 255],
        }));
    }

    // Materials (MToon 1.0, VRM 0.x materialProperties, or standard PBR fallback)
    let v0_mat_props = doc_json
        .pointer("/extensions/VRM/materialProperties")
        .and_then(Value::as_array);
    let raw_materials = doc_json.get("materials").and_then(Value::as_array);
    let mut materials: Vec<VrmMaterial> = Vec::new();
    for (idx, mat) in gltf.materials().enumerate() {
        let pbr = mat.pbr_metallic_roughness();
        let mut out = VrmMaterial {
            base_color: Vec4::from(pbr.base_color_factor()),
            base_tex: pbr.base_color_texture().map(|t| t.texture().index()),
            alpha_mode: match mat.alpha_mode() {
                gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
                gltf::material::AlphaMode::Mask => AlphaMode::Mask,
                gltf::material::AlphaMode::Blend => AlphaMode::Blend,
            },
            alpha_cutoff: mat.alpha_cutoff().unwrap_or(0.5),
            ..VrmMaterial::default()
        };
        out.shade_color = Vec4::new(
            (out.base_color.x * 0.86).clamp(0.0, 1.0),
            (out.base_color.y * 0.80).clamp(0.0, 1.0),
            (out.base_color.z * 0.85).clamp(0.0, 1.0),
            out.base_color.w,
        );
        if let Some(mtoon) = raw_materials
            .and_then(|arr| arr.get(idx))
            .and_then(|m| m.pointer("/extensions/VRMC_materials_mtoon"))
        {
            apply_mtoon_10(&mut out, mtoon);
        } else if let Some(prop) = v0_mat_props.and_then(|arr| arr.get(idx)) {
            apply_mtoon_0x(&mut out, prop);
        }
        // If no dedicated shade texture, share base texture.
        if out.shade_tex.is_none() {
            out.shade_tex = out.base_tex;
        }
        materials.push(out);
    }
    if materials.is_empty() {
        materials.push(VrmMaterial::default());
    }

    // Primary skin
    let mut skin_joints = Vec::new();
    let mut inverse_bind_matrices = Vec::new();
    if let Some(skin) = gltf.skins().next() {
        skin_joints = skin.joints().map(|j| j.index()).collect();
        if let Some(ibm_acc) = skin.inverse_bind_matrices() {
            inverse_bind_matrices = read_mat4_accessor(blob, &ibm_acc);
        }
        while inverse_bind_matrices.len() < skin_joints.len() {
            inverse_bind_matrices.push(Mat4::IDENTITY);
        }
    }

    // Mesh primitives attached to nodes
    let mut primitives = Vec::new();
    for node in gltf.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        let node_idx = node.index();
        let mesh_idx = mesh.index();
        let is_skinned = node.skin().is_some() && !skin_joints.is_empty();
        for prim in mesh.primitives() {
            let Some(pos_acc) = prim.get(&gltf::Semantic::Positions) else {
                continue;
            };
            let positions = read_vec3_accessor(blob, &pos_acc);
            if positions.is_empty() {
                continue;
            }
            let normals = prim
                .get(&gltf::Semantic::Normals)
                .map(|a| read_vec3_accessor(blob, &a))
                .filter(|v| v.len() == positions.len())
                .unwrap_or_else(|| vec![Vec3::Y; positions.len()]);
            let uvs = prim
                .get(&gltf::Semantic::TexCoords(0))
                .map(|a| read_vec2_accessor(blob, &a))
                .filter(|v| v.len() == positions.len())
                .unwrap_or_else(|| vec![Vec2::ZERO; positions.len()]);
            let joints = if is_skinned {
                prim.get(&gltf::Semantic::Joints(0))
                    .map(|a| read_u16x4_accessor(blob, &a))
                    .filter(|v| v.len() == positions.len())
                    .unwrap_or_else(|| vec![[0; 4]; positions.len()])
            } else {
                Vec::new()
            };
            let weights = if is_skinned {
                prim.get(&gltf::Semantic::Weights(0))
                    .map(|a| read_f32x4_accessor(blob, &a))
                    .filter(|v| v.len() == positions.len())
                    .unwrap_or_else(|| vec![[1.0, 0.0, 0.0, 0.0]; positions.len()])
            } else {
                Vec::new()
            };
            let indices = prim
                .indices()
                .map(|a| read_indices_accessor(blob, &a))
                .unwrap_or_else(|| (0..positions.len() as u32).collect());
            if indices.len() < 3 {
                continue;
            }
            let mut morph_targets = Vec::new();
            for target in prim.morph_targets() {
                let deltas = if let Some(tp) = target.positions() {
                    let raw = read_vec3_accessor(blob, &tp);
                    raw.into_iter()
                        .enumerate()
                        .filter_map(|(i, d)| (d.length_squared() > 1e-10).then_some((i as u32, d)))
                        .collect()
                } else {
                    Vec::new()
                };
                morph_targets.push(MorphTargetSparse { deltas });
            }
            let mat_idx = prim
                .material()
                .index()
                .unwrap_or(0)
                .min(materials.len().saturating_sub(1));
            primitives.push(VrmPrimitive {
                node_index: node_idx,
                mesh_index: mesh_idx,
                material_index: mat_idx,
                positions,
                normals,
                uvs,
                joints,
                weights,
                indices,
                morph_targets,
                skinned: is_skinned,
            });
        }
    }

    if primitives.is_empty() {
        return Err("VRM model contains no renderable mesh primitives.".to_string());
    }

    // Rest bounding box (for auto-framing any avatar height cleanly)
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for prim in &primitives {
        for p in &prim.positions {
            if p.y.is_finite() {
                min_y = min_y.min(p.y);
                max_y = max_y.max(p.y);
            }
        }
    }
    if !min_y.is_finite() || !max_y.is_finite() || max_y <= min_y {
        min_y = 0.0;
        max_y = 1.6;
    }
    let height = (max_y - min_y).max(0.2);

    Ok(VrmModelData {
        name,
        version,
        nodes,
        roots,
        skin_joints,
        inverse_bind_matrices,
        primitives,
        materials,
        textures,
        human_bones,
        expressions,
        look_at_expression,
        springs,
        min_y,
        height,
    })
}

fn parse_glb_json(bytes: &[u8]) -> Result<Value, String> {
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Err("File is not a GLB/VRM binary.".to_string());
    }
    let chunk_len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let chunk_type = &bytes[16..20];
    if chunk_type != b"JSON" || 20 + chunk_len > bytes.len() {
        return Err("GLB JSON chunk is missing or truncated.".to_string());
    }
    serde_json::from_slice(&bytes[20..20 + chunk_len])
        .map_err(|e| format!("Invalid VRM JSON chunk: {e}"))
}

fn decode_texture(bytes: &[u8]) -> Option<VrmTexture> {
    let mut img = image::load_from_memory(bytes).ok()?;
    if img.width() > MAX_TEXTURE_DIM || img.height() > MAX_TEXTURE_DIM {
        img = img.resize(MAX_TEXTURE_DIM, MAX_TEXTURE_DIM, FilterType::Triangle);
    }
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Some(VrmTexture { width, height, rgba: rgba.into_raw() })
}

fn parse_vec3_json(v: Option<&Value>, default: Vec3) -> Vec3 {
    v.and_then(Value::as_array)
        .filter(|a| a.len() >= 3)
        .map(|a| {
            Vec3::new(
                a[0].as_f64().unwrap_or(default.x as f64) as f32,
                a[1].as_f64().unwrap_or(default.y as f64) as f32,
                a[2].as_f64().unwrap_or(default.z as f64) as f32,
            )
        })
        .unwrap_or(default)
}

fn parse_vec4_json(v: Option<&Value>, default: Vec4) -> Vec4 {
    v.and_then(Value::as_array)
        .filter(|a| a.len() >= 4)
        .map(|a| {
            Vec4::new(
                a[0].as_f64().unwrap_or(default.x as f64) as f32,
                a[1].as_f64().unwrap_or(default.y as f64) as f32,
                a[2].as_f64().unwrap_or(default.z as f64) as f32,
                a[3].as_f64().unwrap_or(default.w as f64) as f32,
            )
        })
        .unwrap_or(default)
}

fn apply_mtoon_10(mat: &mut VrmMaterial, mtoon: &Value) {
    if let Some(arr) = mtoon.get("shadeColorFactor").and_then(Value::as_array) {
        if arr.len() >= 3 {
            mat.shade_color = Vec4::new(
                arr[0].as_f64().unwrap_or(0.8) as f32,
                arr[1].as_f64().unwrap_or(0.8) as f32,
                arr[2].as_f64().unwrap_or(0.8) as f32,
                1.0,
            );
        }
    }
    if let Some(idx) = mtoon.pointer("/shadeMultiplyTexture/index").and_then(Value::as_u64) {
        mat.shade_tex = Some(idx as usize);
    }
    if let Some(v) = mtoon.get("shadingShiftFactor").and_then(Value::as_f64) {
        mat.shade_shift = v as f32;
    }
    if let Some(v) = mtoon.get("shadingToonyFactor").and_then(Value::as_f64) {
        mat.shade_toony = v as f32;
    }
    if let Some(arr) = mtoon.get("parametricRimColorFactor").and_then(Value::as_array) {
        if arr.len() >= 3 {
            let rim = Vec3::new(
                arr[0].as_f64().unwrap_or(0.0) as f32,
                arr[1].as_f64().unwrap_or(0.0) as f32,
                arr[2].as_f64().unwrap_or(0.0) as f32,
            );
            if rim.length_squared() > 1e-4 {
                mat.rim_color = rim;
                mat.rim_strength = 0.28;
            } else {
                mat.rim_color = Vec3::splat(0.92);
                mat.rim_strength = 0.14;
            }
        }
    }
    if let Some(v) = mtoon.get("parametricRimFresnelPowerFactor").and_then(Value::as_f64) {
        mat.rim_power = (v as f32).clamp(1.0, 12.0);
    }
    if let Some(v) = mtoon.get("renderQueueOffsetNumber").and_then(Value::as_i64) {
        mat.render_queue_offset = v as i32;
    }
}

fn apply_mtoon_0x(mat: &mut VrmMaterial, prop: &Value) {
    if let Some(v) = prop.pointer("/vectorProperties/_ShadeColor") {
        mat.shade_color = parse_vec4_json(Some(v), mat.shade_color);
    }
    if let Some(v) = prop.pointer("/vectorProperties/_RimColor") {
        let c = parse_vec4_json(Some(v), Vec4::ZERO);
        if c.truncate().length_squared() > 1e-4 {
            mat.rim_color = c.truncate();
            mat.rim_strength = 0.26;
        }
    }
    if let Some(v) = prop.pointer("/floatProperties/_ShadeShift").and_then(Value::as_f64) {
        mat.shade_shift = v as f32;
    }
    if let Some(v) = prop.pointer("/floatProperties/_ShadeToony").and_then(Value::as_f64) {
        mat.shade_toony = v as f32;
    }
    if let Some(idx) = prop.pointer("/textureProperties/_ShadeTexture").and_then(Value::as_u64) {
        mat.shade_tex = Some(idx as usize);
    }
    if let Some(q) = prop.get("renderQueue").and_then(Value::as_i64) {
        mat.render_queue_offset = (q - 2000) as i32;
    }
}

fn parse_vrm1_bones(v1: &Value) -> HashMap<HumanBone, usize> {
    let mut out = HashMap::new();
    let Some(map) = v1.pointer("/humanoid/humanBones").and_then(Value::as_object) else {
        return out;
    };
    for (k, v) in map {
        if let (Some(bone), Some(node)) = (HumanBone::from_name(k), v.get("node").and_then(Value::as_u64)) {
            out.insert(bone, node as usize);
        }
    }
    out
}

fn parse_vrm0_bones(v0: &Value) -> HashMap<HumanBone, usize> {
    let mut out = HashMap::new();
    let Some(arr) = v0.pointer("/humanoid/humanBones").and_then(Value::as_array) else {
        return out;
    };
    for item in arr {
        let name = item.get("bone").and_then(Value::as_str);
        let node = item.get("node").and_then(Value::as_u64);
        if let (Some(name), Some(node)) = (name, node) {
            if let Some(bone) = HumanBone::from_name(name) {
                out.insert(bone, node as usize);
            }
        }
    }
    out
}

fn parse_vrm1_expressions(v1: &Value) -> HashMap<String, VrmExpression> {
    let mut out = HashMap::new();
    let Some(preset) = v1.pointer("/expressions/preset").and_then(Value::as_object) else {
        return out;
    };
    for (name, val) in preset {
        let mut binds = Vec::new();
        if let Some(arr) = val.get("morphTargetBinds").and_then(Value::as_array) {
            for b in arr {
                let node = b.get("node").and_then(Value::as_u64).map(|n| n as usize);
                let idx = b.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let weight = b.get("weight").and_then(Value::as_f64).unwrap_or(1.0) as f32;
                binds.push(ExprBind { node_index: node, mesh_index: None, morph_index: idx, weight });
            }
        }
        let override_blink = val
            .get("overrideBlink")
            .and_then(Value::as_str)
            .is_some_and(|s| s == "block");
        out.insert(name.clone(), VrmExpression { binds, override_blink });
    }
    out
}

fn parse_vrm0_expressions(v0: &Value) -> HashMap<String, VrmExpression> {
    let mut out = HashMap::new();
    let Some(groups) = v0.pointer("/blendShapeMaster/blendShapeGroups").and_then(Value::as_array) else {
        return out;
    };
    for g in groups {
        let raw_name = g
            .get("presetName")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && *s != "unknown")
            .or_else(|| g.get("name").and_then(Value::as_str));
        let Some(name) = raw_name else { continue };
        let lower = name.to_ascii_lowercase();
        let canonical = match lower.as_str() {
            "joy" => "happy",
            "fun" => "relaxed",
            "sorrow" => "sad",
            "a" => "aa",
            "i" => "ih",
            "u" => "ou",
            "e" => "ee",
            "o" => "oh",
            other => other,
        };
        let mut binds = Vec::new();
        if let Some(arr) = g.get("binds").and_then(Value::as_array) {
            for b in arr {
                let mesh = b.get("mesh").and_then(Value::as_u64).map(|n| n as usize);
                let idx = b.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                let weight = (b.get("weight").and_then(Value::as_f64).unwrap_or(100.0) / 100.0) as f32;
                binds.push(ExprBind { node_index: None, mesh_index: mesh, morph_index: idx, weight });
            }
        }
        out.insert(canonical.to_string(), VrmExpression { binds, override_blink: false });
    }
    out
}

fn parse_vrm1_springs(sb: &Value) -> Vec<SpringChainSpec> {
    let mut out = Vec::new();
    let Some(springs) = sb.get("springs").and_then(Value::as_array) else {
        return out;
    };
    for s in springs {
        let mut joints = Vec::new();
        if let Some(arr) = s.get("joints").and_then(Value::as_array) {
            for j in arr {
                let Some(node) = j.get("node").and_then(Value::as_u64) else { continue };
                joints.push(SpringJointSpec {
                    node: node as usize,
                    stiffness: j.get("stiffness").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                    drag: j.get("dragForce").and_then(Value::as_f64).unwrap_or(0.4) as f32,
                    gravity_power: j.get("gravityPower").and_then(Value::as_f64).unwrap_or(0.0) as f32,
                    gravity_dir: parse_vec3_json(j.get("gravityDir"), Vec3::NEG_Y).normalize_or(Vec3::NEG_Y),
                });
            }
        }
        if joints.len() >= 2 {
            out.push(SpringChainSpec { joints });
        }
    }
    out
}

fn parse_vrm0_springs(v0: &Value) -> Vec<SpringChainSpec> {
    let mut out = Vec::new();
    let Some(groups) = v0.pointer("/secondaryAnimation/boneGroups").and_then(Value::as_array) else {
        return out;
    };
    for g in groups {
        let stiffness = g.get("stiffiness").or_else(|| g.get("stiffness")).and_then(Value::as_f64).unwrap_or(1.0) as f32;
        let drag = g.get("dragForce").and_then(Value::as_f64).unwrap_or(0.4) as f32;
        let gravity_power = g.get("gravityPower").and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let gravity_dir = parse_vec3_json(
            g.get("gravityDir").and_then(|d| {
                Some(serde_json::json!([
                    d.get("x").and_then(Value::as_f64).unwrap_or(0.0),
                    d.get("y").and_then(Value::as_f64).unwrap_or(-1.0),
                    d.get("z").and_then(Value::as_f64).unwrap_or(0.0),
                ]))
            }).as_ref(),
            Vec3::NEG_Y,
        ).normalize_or(Vec3::NEG_Y);
        if let Some(bones) = g.get("bones").and_then(Value::as_array) {
            let mut joints = Vec::new();
            for b in bones {
                if let Some(n) = b.as_u64() {
                    joints.push(SpringJointSpec {
                        node: n as usize,
                        stiffness,
                        drag,
                        gravity_power,
                        gravity_dir,
                    });
                }
            }
            if joints.len() >= 2 {
                out.push(SpringChainSpec { joints });
            }
        }
    }
    out
}

fn accessor_slice<'a>(blob: &'a [u8], acc: &Accessor<'_>) -> Option<(&'a [u8], usize, usize)> {
    let view = acc.view()?;
    let elem_size = acc.size();
    let stride = view.stride().unwrap_or(elem_size);
    let base = view.offset().saturating_add(acc.offset());
    let needed = if acc.count() == 0 {
        0
    } else {
        base.saturating_add((acc.count() - 1) * stride + elem_size)
    };
    if needed > blob.len() {
        return None;
    }
    Some((&blob[base..], stride, acc.count()))
}

fn read_f32_le(slice: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([slice[off], slice[off + 1], slice[off + 2], slice[off + 3]])
}

fn read_u16_le(slice: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([slice[off], slice[off + 1]])
}

fn read_u32_le(slice: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([slice[off], slice[off + 1], slice[off + 2], slice[off + 3]])
}

fn read_vec3_accessor(blob: &[u8], acc: &Accessor<'_>) -> Vec<Vec3> {
    let mut out = if let Some((data, stride, count)) = accessor_slice(blob, acc) {
        if acc.data_type() == DataType::F32 && acc.dimensions() == Dimensions::Vec3 {
            (0..count)
                .map(|i| {
                    let o = i * stride;
                    Vec3::new(read_f32_le(data, o), read_f32_le(data, o + 4), read_f32_le(data, o + 8))
                })
                .collect()
        } else {
            vec![Vec3::ZERO; acc.count()]
        }
    } else {
        vec![Vec3::ZERO; acc.count()]
    };

    if let Some(sparse) = acc.sparse() {
        let count = sparse.count();
        let idx_view = sparse.indices().view();
        let idx_base = idx_view.offset().saturating_add(sparse.indices().offset());
        let val_view = sparse.values().view();
        let val_base = val_view.offset().saturating_add(sparse.values().offset());
        let idx_size = sparse.indices().index_type().size();
        for i in 0..count {
            let io = idx_base + i * idx_size;
            if io + idx_size > blob.len() {
                break;
            }
            let target_idx = match sparse.indices().index_type() {
                gltf::accessor::sparse::IndexType::U8 => blob[io] as usize,
                gltf::accessor::sparse::IndexType::U16 => read_u16_le(blob, io) as usize,
                gltf::accessor::sparse::IndexType::U32 => read_u32_le(blob, io) as usize,
            };
            let vo = val_base + i * 12;
            if target_idx < out.len() && vo + 12 <= blob.len() {
                out[target_idx] = Vec3::new(read_f32_le(blob, vo), read_f32_le(blob, vo + 4), read_f32_le(blob, vo + 8));
            }
        }
    }
    out
}

fn read_vec2_accessor(blob: &[u8], acc: &Accessor<'_>) -> Vec<Vec2> {
    let Some((data, stride, count)) = accessor_slice(blob, acc) else {
        return Vec::new();
    };
    if acc.data_type() != DataType::F32 || acc.dimensions() != Dimensions::Vec2 {
        return vec![Vec2::ZERO; count];
    }
    (0..count)
        .map(|i| {
            let o = i * stride;
            Vec2::new(read_f32_le(data, o), read_f32_le(data, o + 4))
        })
        .collect()
}

fn read_u16x4_accessor(blob: &[u8], acc: &Accessor<'_>) -> Vec<[u16; 4]> {
    let Some((data, stride, count)) = accessor_slice(blob, acc) else {
        return Vec::new();
    };
    match acc.data_type() {
        DataType::U8 => (0..count)
            .map(|i| {
                let o = i * stride;
                [data[o] as u16, data[o + 1] as u16, data[o + 2] as u16, data[o + 3] as u16]
            })
            .collect(),
        DataType::U16 => (0..count)
            .map(|i| {
                let o = i * stride;
                [
                    read_u16_le(data, o),
                    read_u16_le(data, o + 2),
                    read_u16_le(data, o + 4),
                    read_u16_le(data, o + 6),
                ]
            })
            .collect(),
        _ => vec![[0; 4]; count],
    }
}

fn read_f32x4_accessor(blob: &[u8], acc: &Accessor<'_>) -> Vec<[f32; 4]> {
    let Some((data, stride, count)) = accessor_slice(blob, acc) else {
        return Vec::new();
    };
    match acc.data_type() {
        DataType::F32 => (0..count)
            .map(|i| {
                let o = i * stride;
                [
                    read_f32_le(data, o),
                    read_f32_le(data, o + 4),
                    read_f32_le(data, o + 8),
                    read_f32_le(data, o + 12),
                ]
            })
            .collect(),
        DataType::U8 => (0..count)
            .map(|i| {
                let o = i * stride;
                [
                    data[o] as f32 / 255.0,
                    data[o + 1] as f32 / 255.0,
                    data[o + 2] as f32 / 255.0,
                    data[o + 3] as f32 / 255.0,
                ]
            })
            .collect(),
        DataType::U16 => (0..count)
            .map(|i| {
                let o = i * stride;
                [
                    read_u16_le(data, o) as f32 / 65535.0,
                    read_u16_le(data, o + 2) as f32 / 65535.0,
                    read_u16_le(data, o + 4) as f32 / 65535.0,
                    read_u16_le(data, o + 6) as f32 / 65535.0,
                ]
            })
            .collect(),
        _ => vec![[1.0, 0.0, 0.0, 0.0]; count],
    }
}

fn read_indices_accessor(blob: &[u8], acc: &Accessor<'_>) -> Vec<u32> {
    let Some((data, stride, count)) = accessor_slice(blob, acc) else {
        return Vec::new();
    };
    match acc.data_type() {
        DataType::U8 => (0..count).map(|i| data[i * stride] as u32).collect(),
        DataType::U16 => (0..count).map(|i| read_u16_le(data, i * stride) as u32).collect(),
        DataType::U32 => (0..count).map(|i| read_u32_le(data, i * stride)).collect(),
        _ => Vec::new(),
    }
}

fn read_mat4_accessor(blob: &[u8], acc: &Accessor<'_>) -> Vec<Mat4> {
    let Some((data, stride, count)) = accessor_slice(blob, acc) else {
        return Vec::new();
    };
    if acc.data_type() != DataType::F32 || acc.dimensions() != Dimensions::Mat4 {
        return vec![Mat4::IDENTITY; count];
    }
    (0..count)
        .map(|i| {
            let o = i * stride;
            let mut m = [0.0f32; 16];
            for k in 0..16 {
                m[k] = read_f32_le(data, o + k * 4);
            }
            Mat4::from_cols_array(&m)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_user_sunna_vrm10_model_and_skins_finite_frame() {
        let path = Path::new("/home/tomato/ssd/data/Projects/natki/natki-pc/docs/models/4903294028872374478.vrm");
        if !path.exists() {
            return;
        }
        let model = load_vrm_file(path).expect("Sunna VRM 1.0 should load cleanly");
        assert_eq!(model.name, "Sunna");
        assert_eq!(model.version, VrmVersion::V10);
        assert_eq!(model.primitives.len(), 22);
        assert!(model.human_bones.contains_key(&HumanBone::Head));
        assert!(model.human_bones.contains_key(&HumanBone::LeftUpperArm));
        assert!(model.human_bones.contains_key(&HumanBone::RightUpperArm));
        assert!(model.expressions.contains_key("blink"));
        assert!(model.expressions.contains_key("happy"));
        assert!(model.expressions.contains_key("aa"));
        assert!(model.height > 0.5 && model.height < 3.0);

        let mut anim = crate::pet3d::anim::PetAnimState::new(&model);
        let mut verts = Vec::new();
        for _ in 0..60 {
            anim.step_and_skin(
                &model,
                1.0 / 60.0,
                crate::pet3d::anim::AnimInputs {
                    pose: natki_core::companion::PetPose::Sitting,
                    playing: true,
                    audio_level: 0.4,
                    bass: 0.5,
                    look_x: 0.0,
                    look_y: 0.0,
                    talking: true,
                    head_pat: false,
                    dragging: false,
                    drag_vx: 0.0,
                    audio_reactive: true,
                },
                &mut verts,
            );
        }
        assert!(!verts.is_empty());
        assert!(verts.iter().all(|v| v.pos[0].is_finite() && v.pos[1].is_finite() && v.pos[2].is_finite()));

        // Verify VRM Normalized Bone Space Sitting pose actually lowers arms and bends legs forward/down.
        let l_ua = anim.bone_world_pos(&model, HumanBone::LeftUpperArm).expect("leftUpperArm");
        let l_la = anim.bone_world_pos(&model, HumanBone::LeftLowerArm).expect("leftLowerArm");
        let r_ua = anim.bone_world_pos(&model, HumanBone::RightUpperArm).expect("rightUpperArm");
        let r_la = anim.bone_world_pos(&model, HumanBone::RightLowerArm).expect("rightLowerArm");
        assert!(l_la.y < l_ua.y - 0.08, "left arm should hang below T-pose: {l_ua:?} -> {l_la:?}");
        assert!(r_la.y < r_ua.y - 0.08, "right arm should hang below T-pose: {r_ua:?} -> {r_la:?}");

        let l_ul = anim.bone_world_pos(&model, HumanBone::LeftUpperLeg).expect("leftUpperLeg");
        let l_ll = anim.bone_world_pos(&model, HumanBone::LeftLowerLeg).expect("leftLowerLeg");
        let l_ft = anim.bone_world_pos(&model, HumanBone::LeftFoot).expect("leftFoot");
        let r_ul = anim.bone_world_pos(&model, HumanBone::RightUpperLeg).expect("rightUpperLeg");
        let r_ll = anim.bone_world_pos(&model, HumanBone::RightLowerLeg).expect("rightLowerLeg");
        let r_ft = anim.bone_world_pos(&model, HumanBone::RightFoot).expect("rightFoot");
        assert!(l_ll.z > l_ul.z + 0.12, "left thigh should pitch forward (+Z): {l_ul:?} -> {l_ll:?}");
        assert!(r_ll.z > r_ul.z + 0.12, "right thigh should pitch forward (+Z): {r_ul:?} -> {r_ll:?}");
        assert!(l_ft.y < l_ll.y - 0.12, "left shin should hang down (-Y): {l_ll:?} -> {l_ft:?}");
        assert!(r_ft.y < r_ll.y - 0.12, "right shin should hang down (-Y): {r_ll:?} -> {r_ft:?}");
    }
}
