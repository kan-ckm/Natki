// the gaussian blur, shrink the picture first, then two passes of a kernel that reads two texels per bilinear tap

struct Params {
    // where this pass draws, x y w h in target pixels
    dst: vec4<f32>,
    // the target texture's size
    target_size: vec4<f32>,
    // the part of the source that may be read, x0 y0 x1 y1 in source pixels, and reads past it hold the edge
    src: vec4<f32>,
    // source pixel = (target pixel - dst.xy) * map.xy + map.zw
    map: vec4<f32>,
    // source texture size, then the blur direction
    tex: vec4<f32>,
    // tap pairs, centre weight, bloom threshold, bloom knee
    misc: vec4<f32>,
    // (offset, weight) pairs, two per slot
    kernel: array<vec4<f32>, 24>,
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
    let p = params.dst.xy + params.dst.zw * corner;
    var out: VOut;
    out.pos = vec4<f32>(p / params.target_size.xy * vec2(2.0, -2.0) + vec2(-1.0, 1.0), 0.0, 1.0);
    out.p = p;
    return out;
}

fn fetch(px: vec2<f32>) -> vec4<f32> {
    let q = clamp(px, params.src.xy + vec2(0.5), params.src.zw - vec2(0.5));
    return textureSampleLevel(tex, samp, q / params.tex.xy, 0.0);
}

// averages each k by k block, one bilinear tap per 2 by 2, so nothing aliases on the way down
@fragment
fn fs_down(in: VOut) -> @location(0) vec4<f32> {
    let k = i32(params.map.x + 0.5);
    let corner = (in.p - params.dst.xy - vec2(0.5)) * params.map.xy + params.map.zw;
    var sum = vec4(0.0);
    var n = 0.0;
    if (k <= 1) {
        sum = fetch(corner + vec2(0.5));
        n = 1.0;
    } else {
        let half_k = k / 2;
        for (var j = 0; j < half_k; j++) {
            for (var i = 0; i < half_k; i++) {
                sum += fetch(corner + vec2(f32(2 * i + 1), f32(2 * j + 1)));
                n += 1.0;
            }
        }
    }
    return sum / n;
}

@fragment
fn fs_gauss(in: VOut) -> @location(0) vec4<f32> {
    let p = (in.p - params.dst.xy) * params.map.xy + params.map.zw;
    let dir = params.tex.zw;
    var sum = fetch(p) * params.misc.y;
    let pairs = i32(params.misc.x);
    for (var i = 0; i < pairs; i++) {
        let slot = params.kernel[i / 2];
        let tap = select(slot.xy, slot.zw, (i & 1) == 1);
        sum += (fetch(p + dir * tap.x) + fetch(p - dir * tap.x)) * tap.y;
    }
    return sum;
}
