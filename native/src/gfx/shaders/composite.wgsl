// lays a finished picture (a layer, a blur, a glow) back onto its parent, scaled, clipped to a rounded shape, masked and colour adjusted

struct Params {
    // where the picture lands, x y w h in scene pixels
    dst: vec4<f32>,
    // the target's scene origin, then its texture size
    view: vec4<f32>,
    // the part of the texture that maps onto dst, x0 y0 x1 y1
    src: vec4<f32>,
    // texture size, opacity, then glow gain, and above zero the picture becomes the tint with its alpha scaled by the gain
    tex: vec4<f32>,
    // rounded clip, x0 y0 x1 y1 in scene pixels
    clip: vec4<f32>,
    radii: vec4<f32>,
    // premultiplied colour for the tinted mode
    tint: vec4<f32>,
    // linear mask from xy to zw, scene pixels
    mask: vec4<f32>,
    // alpha at the start, alpha at the end, mask on, eased
    mask_alpha: vec4<f32>,
    // saturation, brightness, write linear light (srgb surfaces), dither
    adjust: vec4<f32>,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) p: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> VOut {
    let corner = vec2<f32>(f32(vi & 1u), f32(vi >> 1u));
    // nothing outside the clip can show, so only that much gets drawn
    let lo = max(params.dst.xy, params.clip.xy);
    let hi = max(min(params.dst.xy + params.dst.zw, params.clip.zw), lo);
    let p = mix(lo, hi, corner);
    var out: VOut;
    out.pos = vec4<f32>((p - params.view.xy) / params.view.zw * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
    out.p = p;
    return out;
}

fn sd_round_box(p: vec2<f32>, half: vec2<f32>, r4: vec4<f32>) -> f32 {
    let side = select(r4.xw, r4.yz, p.x > 0.0);
    let r = min(select(side.x, side.y, p.y > 0.0), min(half.x, half.y));
    let q = abs(p) - half + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2(0.0))) - r;
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let s = max(c, vec3(0.0));
    return select(pow((s + 0.055) / 1.055, vec3(2.4)), s / 12.92, s <= vec3(0.04045));
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    let t = (in.p - params.dst.xy) / max(params.dst.zw, vec2(1e-4));
    let px = clamp(mix(params.src.xy, params.src.zw, t), params.src.xy + vec2(0.5), params.src.zw - vec2(0.5));
    var c = textureSampleLevel(tex, samp, px / params.tex.xy, 0.0);

    if (params.tex.w > 0.0) {
        c = params.tint * min(c.a * params.tex.w, 1.0);
    }

    // css saturate() and brightness(), done on premultiplied colour so edges stay clean
    let saturation = params.adjust.x;
    if (saturation != 1.0) {
        let luma = dot(c.rgb, vec3(0.2126, 0.7152, 0.0722));
        c = vec4(clamp(mix(vec3(luma), c.rgb, saturation), vec3(0.0), vec3(c.a)), c.a);
    }
    c = vec4(min(c.rgb * params.adjust.y, vec3(c.a)), c.a);

    if (params.adjust.w > 0.0) {
        let noise = fract(52.9829189 * fract(dot(in.p, vec2(0.06711056, 0.00583715)))) - 0.5;
        c = vec4(clamp(c.rgb + vec3(noise / 255.0) * c.a, vec3(0.0), vec3(c.a)), c.a);
    }

    // rectangular clips are already clamped in vs, so only rounded clips run the sdf
    var coverage = 1.0;
    if (max(max(params.radii.x, params.radii.y), max(params.radii.z, params.radii.w)) > 0.0) {
        let center = (params.clip.xy + params.clip.zw) * 0.5;
        let half = (params.clip.zw - params.clip.xy) * 0.5;
        coverage = clamp(0.5 - sd_round_box(in.p - center, half, params.radii), 0.0, 1.0);
    }

    if (params.mask_alpha.z > 0.5) {
        let d = params.mask.zw - params.mask.xy;
        var m = clamp(dot(in.p - params.mask.xy, d) / max(dot(d, d), 1e-4), 0.0, 1.0);
        if (params.mask_alpha.w > 0.5) {
            m = smoothstep(0.0, 1.0, m);
        }
        coverage *= mix(params.mask_alpha.x, params.mask_alpha.y, m);
    }

    c *= coverage * params.tex.z;
    if (params.adjust.z > 0.5) {
        c = vec4(to_linear(c.rgb / max(c.a, 1e-4)) * c.a, c.a);
    }
    return c;
}

// copies the frame into the window as opaque output so wayland compositors never blend behind it
@fragment
fn fs_present(in: VOut) -> @location(0) vec4<f32> {
    let c = textureSampleLevel(tex, samp, in.p / params.tex.xy, 0.0);
    var rgb = clamp(c.rgb, vec3(0.0), vec3(1.0));
    if (params.adjust.z > 0.5) {
        rgb = to_linear(rgb);
    }
    let a = select(1.0, clamp(c.a, 0.0, 1.0), params.adjust.w > 0.5);
    return vec4(rgb, a);
}
