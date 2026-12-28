// Procedural Desktop-Mate / Mate-Engine-inspired humanoid animator operating strictly in
// VRM Normalized Bone Space (+X character-left/screen-right, +Y up, +Z forward toward camera).
// Works consistently across arbitrary Blender/Unity bone orientations (VRM 0.x and VRM 1.0).

use super::vrm::{HumanBone, VrmModelData, VrmVersion};
use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Mat4, Quat, Vec3};
use natki_core::companion::PetPose;
use std::collections::HashMap;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct PetVertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct AnimInputs {
    pub pose: PetPose,
    pub playing: bool,
    pub audio_level: f32,
    pub bass: f32,
    pub look_x: f32, // -1 (screen left) .. +1 (screen right)
    pub look_y: f32, // -1 (down) .. +1 (up)
    pub talking: bool,
    pub head_pat: bool,
    pub dragging: bool,
    pub drag_vx: f32,
    pub audio_reactive: bool,
}

#[derive(Clone, Debug)]
struct SpringParticle {
    node: usize,
    pos: Vec3,
    prev: Vec3,
    rest_dir: Vec3,
    length: f32,
}

#[derive(Clone, Debug)]
struct SpringChainState {
    particles: Vec<SpringParticle>,
}

pub struct PetAnimState {
    time: f32,
    initialized_pose: bool,
    smooth_look_x: f32,
    smooth_look_y: f32,
    smooth_audio: f32,
    smooth_bass: f32,
    smooth_drag_tilt: f32,
    blink_timer: f32,
    blink_phase: f32,
    talk_phase: f32,
    pat_blend: f32,
    drag_blend: f32,
    sit_blend: f32,
    dance_blend: f32,
    sleep_blend: f32,
    parent_rest_world_rots: Vec<Quat>,
    local_rot: Vec<Quat>,
    local_pos: Vec<Vec3>,
    world_mats: Vec<Mat4>,
    joint_mats: Vec<Mat4>,
    expr_weights: HashMap<String, f32>,
    morph_scratch: Vec<Vec3>,
    springs: Vec<SpringChainState>,
    springs_initialized: bool,
}

impl PetAnimState {
    pub fn new(model: &VrmModelData) -> Self {
        let n = model.nodes.len();
        let jn = model.skin_joints.len();
        let max_verts = model.primitives.iter().map(|p| p.positions.len()).max().unwrap_or(0);

        // Precompute rest-pose parent world rotations so normalized bone rotations map exactly into any rig.
        let mut parent_rest_world_rots = vec![Quat::IDENTITY; n];
        let mut stack: Vec<(usize, Quat)> = Vec::with_capacity(n);
        for &r in &model.roots {
            stack.push((r, Quat::IDENTITY));
        }
        while let Some((idx, parent_q)) = stack.pop() {
            parent_rest_world_rots[idx] = parent_q;
            let wq = (parent_q * model.nodes[idx].rotation).normalize();
            for &kid in &model.nodes[idx].children {
                stack.push((kid, wq));
            }
        }

        Self {
            time: 0.0,
            initialized_pose: false,
            smooth_look_x: 0.0,
            smooth_look_y: 0.0,
            smooth_audio: 0.0,
            smooth_bass: 0.0,
            smooth_drag_tilt: 0.0,
            blink_timer: 2.6,
            blink_phase: 0.0,
            talk_phase: 0.0,
            pat_blend: 0.0,
            drag_blend: 0.0,
            sit_blend: 0.0,
            dance_blend: 0.0,
            sleep_blend: 0.0,
            parent_rest_world_rots,
            local_rot: vec![Quat::IDENTITY; n],
            local_pos: vec![Vec3::ZERO; n],
            world_mats: vec![Mat4::IDENTITY; n],
            joint_mats: vec![Mat4::IDENTITY; jn],
            expr_weights: HashMap::new(),
            morph_scratch: vec![Vec3::ZERO; max_verts],
            springs: Vec::new(),
            springs_initialized: false,
        }
    }

    #[cfg(test)]
    pub fn bone_world_pos(&self, model: &VrmModelData, bone: HumanBone) -> Option<Vec3> {
        let &idx = model.human_bones.get(&bone)?;
        self.world_mats.get(idx).map(|m| m.w_axis.truncate())
    }

    pub fn step_and_skin(
        &mut self,
        model: &VrmModelData,
        raw_dt: f32,
        inputs: AnimInputs,
        out_verts: &mut Vec<PetVertex>,
    ) {
        let dt = raw_dt.clamp(0.0, 1.0 / 30.0);
        self.time += dt;

        // Target pose weights
        let tgt_sit = if matches!(inputs.pose, PetPose::Sitting | PetPose::Sleepy) && !inputs.dragging {
            1.0
        } else {
            0.0
        };
        let tgt_dance = if inputs.pose == PetPose::Dancing && !inputs.dragging { 1.0 } else { 0.0 };
        let tgt_sleep = if inputs.pose == PetPose::Sleepy && !inputs.dragging { 1.0 } else { 0.0 };
        let tgt_drag = if inputs.dragging { 1.0 } else { 0.0 };
        let tgt_pat = if inputs.head_pat { 1.0 } else { 0.0 };

        // Snap on very first frame so character never flashes T-pose on load
        if !self.initialized_pose {
            self.sit_blend = tgt_sit;
            self.dance_blend = tgt_dance;
            self.sleep_blend = tgt_sleep;
            self.drag_blend = tgt_drag;
            self.pat_blend = tgt_pat;
            self.initialized_pose = true;
        } else {
            let k_pose = 1.0 - (-8.0 * dt).exp();
            self.sit_blend += (tgt_sit - self.sit_blend) * k_pose;
            self.dance_blend += (tgt_dance - self.dance_blend) * k_pose;
            self.sleep_blend += (tgt_sleep - self.sleep_blend) * k_pose;
            self.drag_blend += (tgt_drag - self.drag_blend) * (1.0 - (-12.0 * dt).exp());
            self.pat_blend += (tgt_pat - self.pat_blend) * (1.0 - (-9.0 * dt).exp());
        }

        // Smooth cursor look-at & audio signals
        let k_look = 1.0 - (-9.0 * dt).exp();
        self.smooth_look_x += (inputs.look_x.clamp(-1.0, 1.0) - self.smooth_look_x) * k_look;
        self.smooth_look_y += (inputs.look_y.clamp(-1.0, 1.0) - self.smooth_look_y) * k_look;

        let target_audio = if inputs.playing && inputs.audio_reactive {
            inputs.audio_level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let target_bass = if inputs.playing && inputs.audio_reactive {
            inputs.bass.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let k_audio = 1.0 - (-12.0 * dt).exp();
        self.smooth_audio += (target_audio - self.smooth_audio) * k_audio;
        self.smooth_bass += (target_bass - self.smooth_bass) * k_audio;

        let target_tilt = if inputs.dragging {
            (inputs.drag_vx * 0.0014).clamp(-0.34, 0.34)
        } else {
            0.0
        };
        let k_tilt = 1.0 - (-10.0 * dt).exp();
        self.smooth_drag_tilt += (target_tilt - self.smooth_drag_tilt) * k_tilt;

        // Auto blink
        self.blink_timer -= dt;
        if self.blink_timer <= 0.0 {
            self.blink_phase = 1.0;
            self.blink_timer = 2.6 + ((self.time * 1.73).sin() * 0.5 + 0.5) * 2.2;
        }
        let mut blink_w = 0.0f32;
        if self.blink_phase > 0.0 {
            self.blink_phase = (self.blink_phase - dt * 5.5).max(0.0);
            blink_w = (self.blink_phase * std::f32::consts::PI).sin();
        }

        if inputs.talking {
            self.talk_phase += dt * 11.5;
        } else {
            self.talk_phase = 0.0;
        }

        // 1. Reset local node transforms to rest pose
        for (i, node) in model.nodes.iter().enumerate() {
            self.local_rot[i] = node.rotation;
            self.local_pos[i] = node.translation;
        }

        let t = self.time;
        let sit = self.sit_blend;
        let dance = self.dance_blend;
        let sleep = self.sleep_blend;
        let drag = self.drag_blend;
        let pat = self.pat_blend;

        let breath = (t * (1.1 + (1.0 - sleep) * 0.85)).sin();
        let audio_beat = if inputs.playing && inputs.audio_reactive {
            self.smooth_bass * 0.08 + (t * 6.4).sin() * self.smooth_audio * 0.04
        } else {
            0.0
        };
        // Explicit Dancing pose always grooves visibly, amplified further by live audio bass.
        let dance_amp = dance * (0.65 + (if inputs.playing { 0.35 + self.smooth_bass * 0.9 } else { 0.0 }));
        let stand_sway = (1.0 - sit).max(0.0) * (1.0 - drag).max(0.0) * (1.0 - dance).max(0.0);

        // VRM 0.x faces -Z, rotate hips 180° around Y in normalized space so both versions face +Z camera.
        let vrm_flip = if model.version == VrmVersion::V0x {
            Quat::from_rotation_y(std::f32::consts::PI)
        } else {
            Quat::IDENTITY
        };

        // Hips
        let hips_norm = vrm_flip
            * Quat::from_rotation_z(
                self.smooth_drag_tilt
                    + dance_amp * (t * 3.4).sin() * 0.09
                    + stand_sway * (t * 1.1).sin() * 0.025,
            )
            * Quat::from_rotation_y(dance_amp * (t * 3.4).cos() * 0.14)
            * Quat::from_rotation_x(sit * 0.05 + dance_amp * (t * 6.8).sin() * 0.05 + audio_beat * 0.18);
        self.apply_norm_rot(model, HumanBone::Hips, hips_norm);

        if let Some(&hips_idx) = model.human_bones.get(&HumanBone::Hips) {
            let sit_drop = -sit * (model.height * 0.22);
            let bounce_y = (audio_beat * 0.03 + dance_amp * (t * 6.8).sin().abs() * 0.035) * model.height;
            let parent_inv = self.parent_rest_world_rots[hips_idx].inverse();
            self.local_pos[hips_idx] += parent_inv * Vec3::new(0.0, sit_drop + bounce_y, 0.0);
        }

        // Spine & Chest
        self.apply_norm_rot(
            model,
            HumanBone::Spine,
            Quat::from_rotation_x(breath * 0.022 + sleep * 0.14 + dance_amp * (t * 6.8).cos() * 0.05 + audio_beat * 0.28)
                * Quat::from_rotation_z(-dance_amp * (t * 3.4).sin() * 0.07),
        );
        self.apply_norm_rot(
            model,
            HumanBone::Chest,
            Quat::from_rotation_y(self.smooth_look_x * 0.10 + dance_amp * (t * 3.4).sin() * 0.08)
                * Quat::from_rotation_x(breath * 0.025 + sleep * 0.10 - pat * 0.04),
        );

        // Neck & Head (3-tier Look-At in normalized +X left / +Y up / +Z forward space)
        let look_yaw = self.smooth_look_x * (1.0 - sleep * 0.65);
        let look_pitch = self.smooth_look_y * (1.0 - sleep * 0.65);
        self.apply_norm_rot(
            model,
            HumanBone::Neck,
            Quat::from_rotation_y(look_yaw * 0.18)
                * Quat::from_rotation_x(-look_pitch * 0.12 + sleep * 0.18),
        );
        let head_nod = dance_amp * (t * 6.8).sin() * 0.10 + audio_beat * 0.85;
        let head_tilt = pat * 0.18 * (t * 4.2).sin()
            + sleep * 0.16
            + dance_amp * (t * 3.4).sin() * 0.12
            + (t * 0.9).sin() * 0.028;
        self.apply_norm_rot(
            model,
            HumanBone::Head,
            Quat::from_rotation_y(look_yaw * 0.38)
                * Quat::from_rotation_x(-look_pitch * 0.24 + sleep * 0.24 + head_nod)
                * Quat::from_rotation_z(head_tilt),
        );

        // Arms — ALWAYS relaxed down from T-pose in VRM normalized space!
        let base_drop = 1.24 - sit * 0.08 - dance_amp * 0.36 - drag * 0.48;
        let groove_l = dance_amp * (t * 6.8).sin() * 0.28;
        let groove_r = -dance_amp * (t * 6.8).sin() * 0.28;
        let arm_fwd = -sit * 0.22 - dance_amp * 0.20 + breath * 0.025;

        self.apply_norm_rot(
            model,
            HumanBone::LeftUpperArm,
            Quat::from_rotation_x(arm_fwd - dance_amp * (t * 3.4).cos().max(0.0) * 0.25)
                * Quat::from_rotation_z(-base_drop + groove_l),
        );
        self.apply_norm_rot(
            model,
            HumanBone::RightUpperArm,
            Quat::from_rotation_x(arm_fwd - dance_amp * (t * 3.4).sin().max(0.0) * 0.25)
                * Quat::from_rotation_z(base_drop + groove_r),
        );
        self.apply_norm_rot(
            model,
            HumanBone::LeftLowerArm,
            Quat::from_rotation_y(0.28 + dance_amp * 0.32)
                * Quat::from_rotation_x(-0.18 - sit * 0.14 - dance_amp * 0.30),
        );
        self.apply_norm_rot(
            model,
            HumanBone::RightLowerArm,
            Quat::from_rotation_y(-0.28 - dance_amp * 0.32)
                * Quat::from_rotation_x(-0.18 - sit * 0.14 - dance_amp * 0.30),
        );

        // Legs — Sitting pitches thighs FORWARD (-X toward +Z) and bends shins DOWN (+X)!
        let sit_swing_l = if inputs.playing { (t * 3.4).sin() * 0.16 } else { (t * 1.6).sin() * 0.06 };
        let sit_swing_r = -sit_swing_l;
        let drag_kick = drag * (t * 6.0).sin() * 0.18;

        let thigh_pitch = -sit * 1.42 - drag * 0.18 + dance_amp * (t * 6.8).sin().abs() * -0.14;
        let shin_pitch = sit * 1.48 + drag * 0.38 + dance_amp * (t * 6.8).sin().abs() * 0.22;

        self.apply_norm_rot(
            model,
            HumanBone::LeftUpperLeg,
            Quat::from_rotation_x(thigh_pitch + drag_kick * 0.4)
                * Quat::from_rotation_z(sit * 0.06 + stand_sway * 0.03),
        );
        self.apply_norm_rot(
            model,
            HumanBone::RightUpperLeg,
            Quat::from_rotation_x(thigh_pitch - drag_kick * 0.4)
                * Quat::from_rotation_z(-sit * 0.06 - stand_sway * 0.03),
        );
        self.apply_norm_rot(
            model,
            HumanBone::LeftLowerLeg,
            Quat::from_rotation_x(shin_pitch + sit * sit_swing_l),
        );
        self.apply_norm_rot(
            model,
            HumanBone::RightLowerLeg,
            Quat::from_rotation_x(shin_pitch + sit * sit_swing_r),
        );

        // Eye bone look-at for models not using expression lookAt
        if !model.look_at_expression {
            let eye_rot = Quat::from_rotation_y(look_yaw * 0.18)
                * Quat::from_rotation_x(-look_pitch * 0.14);
            self.apply_norm_rot(model, HumanBone::LeftEye, eye_rot);
            self.apply_norm_rot(model, HumanBone::RightEye, eye_rot);
        }

        // 2. Forward kinematics
        self.compute_world_mats(model);

        // 3. Gentle Verlet SpringBone simulation (hair/wings/ribbons)
        self.step_springs(model, dt);

        // 4. Skinning matrices
        for (ji, &node_idx) in model.skin_joints.iter().enumerate() {
            if let (Some(&wm), Some(&ibm)) = (self.world_mats.get(node_idx), model.inverse_bind_matrices.get(ji)) {
                self.joint_mats[ji] = wm * ibm;
            }
        }

        // 5. Expressions
        self.expr_weights.clear();
        let happy_w = (pat * 0.95 + dance_amp * if inputs.playing { 0.45 } else { 0.2 }).clamp(0.0, 1.0);
        let relaxed_w = (sleep * 0.58).clamp(0.0, 1.0);
        let surprised_w = (drag * 0.72).clamp(0.0, 1.0);
        let block_blink = model
            .expressions
            .get("happy")
            .is_some_and(|e| e.override_blink && happy_w > 0.35);
        let final_blink = if block_blink {
            0.0
        } else {
            (blink_w + sleep * 0.66).clamp(0.0, 1.0)
        };
        if final_blink > 0.005 {
            self.expr_weights.insert("blink".into(), final_blink);
        }
        if happy_w > 0.005 {
            self.expr_weights.insert("happy".into(), happy_w);
        }
        if relaxed_w > 0.005 {
            self.expr_weights.insert("relaxed".into(), relaxed_w);
        }
        if surprised_w > 0.005 {
            self.expr_weights.insert("surprised".into(), surprised_w);
        }
        if inputs.talking {
            let s = (self.talk_phase.sin() * 0.5 + 0.5) * 0.85;
            let c = ((self.talk_phase * 0.65).cos() * 0.5 + 0.5) * 0.45;
            self.expr_weights.insert("aa".into(), s);
            self.expr_weights.insert("ih".into(), c);
        }
        if model.look_at_expression {
            if look_yaw > 0.05 {
                self.expr_weights.insert("lookRight".into(), look_yaw.min(1.0) * 0.55);
            } else if look_yaw < -0.05 {
                self.expr_weights.insert("lookLeft".into(), (-look_yaw).min(1.0) * 0.55);
            }
            if look_pitch > 0.05 {
                self.expr_weights.insert("lookUp".into(), look_pitch.min(1.0) * 0.45);
            } else if look_pitch < -0.05 {
                self.expr_weights.insert("lookDown".into(), (-look_pitch).min(1.0) * 0.45);
            }
        }

        // 6. Morph targets + Linear Blend Skinning into reusable output buffer
        let total_verts: usize = model.primitives.iter().map(|p| p.positions.len()).sum();
        out_verts.clear();
        if out_verts.capacity() < total_verts {
            out_verts.reserve(total_verts - out_verts.capacity());
        }
        for prim in &model.primitives {
            let vcount = prim.positions.len();
            if self.morph_scratch.len() < vcount {
                self.morph_scratch.resize(vcount, Vec3::ZERO);
            }
            self.morph_scratch[..vcount].copy_from_slice(&prim.positions);

            if !prim.morph_targets.is_empty() && !self.expr_weights.is_empty() {
                for (expr_name, &ew) in &self.expr_weights {
                    let Some(expr) = model.expressions.get(expr_name) else {
                        continue;
                    };
                    for bind in &expr.binds {
                        let matches_node = bind.node_index.is_some_and(|n| n == prim.node_index);
                        let matches_mesh = bind.mesh_index.is_some_and(|m| m == prim.mesh_index);
                        if !matches_node && !matches_mesh {
                            continue;
                        }
                        let w = ew * bind.weight;
                        if w <= 0.002 {
                            continue;
                        }
                        if let Some(target) = prim.morph_targets.get(bind.morph_index) {
                            for &(vi, delta) in &target.deltas {
                                if let Some(slot) = self.morph_scratch.get_mut(vi as usize) {
                                    *slot += delta * w;
                                }
                            }
                        }
                    }
                }
            }

            if prim.skinned && !self.joint_mats.is_empty() {
                for i in 0..vcount {
                    let p = self.morph_scratch[i];
                    let n = prim.normals[i];
                    let j = prim.joints[i];
                    let w = prim.weights[i];
                    let wsum = w[0] + w[1] + w[2] + w[3];
                    let inv = if wsum > 1e-4 { 1.0 / wsum } else { 1.0 };

                    let mut sp = Vec3::ZERO;
                    let mut sn = Vec3::ZERO;
                    for k in 0..4 {
                        let wk = w[k] * inv;
                        if wk <= 1e-4 {
                            continue;
                        }
                        let ji = (j[k] as usize).min(self.joint_mats.len() - 1);
                        let m = self.joint_mats[ji];
                        sp += m.transform_point3(p) * wk;
                        sn += m.transform_vector3(n) * wk;
                    }
                    let sn = sn.normalize_or(Vec3::Y);
                    out_verts.push(PetVertex {
                        pos: sp.to_array(),
                        normal: sn.to_array(),
                        uv: prim.uvs[i].to_array(),
                    });
                }
            } else {
                let wm = self.world_mats.get(prim.node_index).copied().unwrap_or(Mat4::IDENTITY);
                let nm = Mat3::from_mat4(wm);
                for i in 0..vcount {
                    let sp = wm.transform_point3(self.morph_scratch[i]);
                    let sn = (nm * prim.normals[i]).normalize_or(Vec3::Y);
                    out_verts.push(PetVertex {
                        pos: sp.to_array(),
                        normal: sn.to_array(),
                        uv: prim.uvs[i].to_array(),
                    });
                }
            }
        }
    }

    // Applies a rotation defined in VRM Normalized Bone Space (+X left, +Y up, +Z forward)
    // regardless of the bone's native local rest orientation.
    fn apply_norm_rot(&mut self, model: &VrmModelData, bone: HumanBone, norm_rot: Quat) {
        let Some(&idx) = model.human_bones.get(&bone) else {
            return;
        };
        let wp = self.parent_rest_world_rots[idx];
        let rest_local = model.nodes[idx].rotation;
        self.local_rot[idx] = (wp.inverse() * norm_rot * wp * rest_local).normalize();
    }

    fn compute_world_mats(&mut self, model: &VrmModelData) {
        let mut stack: Vec<(usize, Mat4)> = Vec::with_capacity(model.nodes.len());
        for &r in &model.roots {
            stack.push((r, Mat4::IDENTITY));
        }
        while let Some((idx, parent_mat)) = stack.pop() {
            let local = Mat4::from_scale_rotation_translation(
                model.nodes[idx].scale,
                self.local_rot[idx],
                self.local_pos[idx],
            );
            let wm = parent_mat * local;
            self.world_mats[idx] = wm;
            for &kid in &model.nodes[idx].children {
                stack.push((kid, wm));
            }
        }
    }

    fn step_springs(&mut self, model: &VrmModelData, dt: f32) {
        if model.springs.is_empty() || dt <= 1e-5 {
            return;
        }
        if !self.springs_initialized {
            self.springs.clear();
            for chain in &model.springs {
                let mut particles = Vec::with_capacity(chain.joints.len());
                for w in chain.joints.windows(2) {
                    let p0 = self.world_mats.get(w[0].node).map(|m| m.w_axis.truncate()).unwrap_or(Vec3::ZERO);
                    let p1 = self.world_mats.get(w[1].node).map(|m| m.w_axis.truncate()).unwrap_or(Vec3::ZERO);
                    let diff = p1 - p0;
                    let len = diff.length().max(0.01);
                    let dir = diff / len;
                    let parent_rot_inv = self
                        .world_mats
                        .get(w[0].node)
                        .map(|m| Quat::from_mat4(m).inverse())
                        .unwrap_or(Quat::IDENTITY);
                    particles.push(SpringParticle {
                        node: w[0].node,
                        pos: p1,
                        prev: p1,
                        rest_dir: (parent_rot_inv * dir).normalize_or(Vec3::NEG_Y),
                        length: len,
                    });
                }
                if !particles.is_empty() {
                    self.springs.push(SpringChainState { particles });
                }
            }
            self.springs_initialized = true;
            return;
        }

        let mut modified = false;
        for (ci, chain) in model.springs.iter().enumerate() {
            let Some(state) = self.springs.get_mut(ci) else { continue };
            for (pi, part) in state.particles.iter_mut().enumerate() {
                let spec = &chain.joints[pi];
                let Some(&node_mat) = self.world_mats.get(part.node) else { continue };
                let head_pos = node_mat.w_axis.truncate();
                let target_dir = node_mat.transform_vector3(part.rest_dir).normalize_or(Vec3::NEG_Y);
                let vel = (part.pos - part.prev) * (1.0 - spec.drag.clamp(0.15, 0.95));
                let stiffness_force = target_dir * (spec.stiffness * 0.65 * dt);
                let gravity_force = spec.gravity_dir * (spec.gravity_power * 0.10 * dt);
                let next = part.pos + vel + stiffness_force + gravity_force;
                let constrained = head_pos + (next - head_pos).normalize_or(target_dir) * part.length;
                part.prev = part.pos;
                part.pos = constrained;

                let cur_dir = (constrained - head_pos).normalize_or(target_dir);
                let sway = Quat::from_rotation_arc(target_dir, cur_dir);
                // Clamp deflection gently so hair/ribbons flow softly without ever detaching.
                let (_, angle) = sway.to_axis_angle();
                let blend = if angle > 0.35 { 0.35 / angle } else { 1.0 } * 0.35;
                let damped = Quat::IDENTITY.slerp(sway, blend);
                if let Some(parent_idx) = model.nodes[part.node].parent {
                    let wp = Quat::from_mat4(&self.world_mats[parent_idx]).normalize();
                    self.local_rot[part.node] = (wp.inverse() * damped * wp * self.local_rot[part.node]).normalize();
                    modified = true;
                }
            }
        }
        if modified {
            self.compute_world_mats(model);
        }
    }
}
