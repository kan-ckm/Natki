// MToon-lite cel-shading shader for the optional offscreen 3D VRM companion.
// Outputs sRGB-encoded premultiplied RGBA because LAYER_FORMAT is Rgba8Unorm.

struct CameraUniforms {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    accent_rim: vec4<f32>,
};

struct MaterialUniforms {
    base_color: vec4<f32>,
    shade_color: vec4<f32>,
    rim_color: vec4<f32>,
    params: vec4<f32>, // x: alpha_cutoff, y: shade_shift, z: shade_toony, w: rim_power
    flags: vec4<f32>,  // x: alpha_mode (0 opaque, 1 mask, 2 blend), y: unlit_mix, z: rim_strength, w: 0
};

@group(0) @binding(0) var<uniform> cam: CameraUniforms;

@group(1) @binding(0) var<uniform> mat: MaterialUniforms;
@group(1) @binding(1) var base_tex: texture_2d<f32>;
@group(1) @binding(2) var shade_tex: texture_2d<f32>;
@group(1) @binding(3) var samp: sampler;

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_n: vec3<f32>,
    @location(2) uv: vec2<f32>,
};

fn linear_to_srgb_ch(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    return select(
        1.055 * pow(x, 1.0 / 2.4) - 0.055,
        x * 12.92,
        x <= 0.0031308,
    );
}

fn linear_to_srgb(rgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        linear_to_srgb_ch(rgb.x),
        linear_to_srgb_ch(rgb.y),
        linear_to_srgb_ch(rgb.z),
    );
}

@vertex
fn vs(in: VsIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = cam.view_proj * vec4<f32>(in.pos, 1.0);
    out.world_pos = in.pos;
    out.world_n = in.normal;
    out.uv = in.uv;
    return out;
}

@fragment
fn fs(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let base_sample = textureSample(base_tex, samp, in.uv) * mat.base_color;
    let alpha_mode = mat.flags.x;
    if (alpha_mode > 0.5 && alpha_mode < 1.5 && base_sample.a < mat.params.x) {
        discard;
    }

    let shade_sample = textureSample(shade_tex, samp, in.uv) * mat.shade_color;
    var n = normalize(in.world_n);
    if (!front) {
        n = -n;
    }
    let l = normalize(cam.light_dir.xyz);
    let v = normalize(cam.camera_pos.xyz - in.world_pos);

    // Flattering MToon-style wrapped NdotL transition for bright, clean anime faces.
    let ndotl = dot(n, l);
    let shift = mat.params.y - 0.14;
    let toony = clamp(mat.params.z, 0.0, 0.99);
    let half_width = (1.0 - toony) * 0.5 + 0.08;
    let lit = smoothstep(shift - half_width, shift + half_width, ndotl);

    var rgb = mix(shade_sample.rgb, base_sample.rgb, lit);
    rgb = mix(rgb, base_sample.rgb, max(mat.flags.y, 0.18));

    // Gentle rim highlight subtly tinted by theme accent.
    let fresnel = pow(clamp(1.0 - max(dot(n, v), 0.0), 0.0, 1.0), max(mat.params.w, 1.0));
    let rim_tint = mix(mat.rim_color.rgb, cam.accent_rim.rgb, cam.accent_rim.a);
    let rim = fresnel * mat.flags.z * smoothstep(0.05, 0.7, lit + 0.35);
    rgb = rgb + rim_tint * rim;

    let out_a = select(1.0, clamp(base_sample.a, 0.0, 1.0), alpha_mode > 1.5);
    if (out_a <= 0.002) {
        discard;
    }
    // Encode linear lighting result back to sRGB, then premultiply for Scene::image.
    let srgb = linear_to_srgb(rgb);
    return vec4<f32>(srgb * out_a, out_a);
}
