// Origami crane: the folded sheet as a mesh, lit as paper. One side dyed, the other white.
struct Uniforms {
    // The view-projection matrix, by rows.
    m0: vec4<f32>,
    m1: vec4<f32>,
    m2: vec4<f32>,
    m3: vec4<f32>,
    // The eye (xyz).
    eye: vec4<f32>,
    // The key light's direction, toward the light (xyz); w: debug view.
    light: vec4<f32>,
    // Canvas size in device pixels, scale, whether the target encodes sRGB itself.
    canvas: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Paper xy, how deep in the stack (0 top .. 1 bottom), unused.
    @location(2) paper: vec4<f32>,
};

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) paper: vec4<f32>,
};

@vertex
fn vs(v: In) -> Out {
    let p = vec4<f32>(v.pos, 1.0);
    var o: Out;
    o.clip = vec4<f32>(dot(u.m0, p), dot(u.m1, p), dot(u.m2, p), dot(u.m3, p));
    o.world = v.pos;
    o.normal = v.normal;
    o.paper = v.paper;
    return o;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs(i: Out, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // The mesh is wound counter-clockwise on the paper's dyed side.
    var n = normalize(i.normal);
    let dyed = front;
    if (!front) { n = -n; }
    let view = normalize(u.eye.xyz - i.world);
    let l = normalize(u.light.xyz);
    let base = select(vec3<f32>(0.93, 0.92, 0.89), vec3<f32>(0.80, 0.12, 0.09), dyed);
    let wrap = clamp((dot(n, l) + 0.35) / 1.35, 0.0, 1.0);
    let sky = 0.5 + 0.5 * n.z;
    let rim = pow(1.0 - clamp(dot(n, view), 0.0, 1.0), 3.0);
    var c = base * (0.18 + 0.20 * sky + 0.78 * wrap) + vec3<f32>(0.05) * rim;
    c = c * (1.0 - 0.25 * i.paper.z);
    if (u.canvas.w < 0.5) { c = to_srgb(c); }
    return vec4<f32>(c, 1.0);
}
