// Origami crane, the light's view: depth only, for the shadows (origami_crane.wgsl reads it).
struct Uniforms {
    m0: vec4<f32>,
    m1: vec4<f32>,
    m2: vec4<f32>,
    m3: vec4<f32>,
    l0: vec4<f32>,
    l1: vec4<f32>,
    l2: vec4<f32>,
    eye: vec4<f32>,
    light: vec4<f32>,
    canvas: vec4<f32>,
    shadow: vec4<f32>,
    focus: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

@vertex
fn vs(@location(0) pos: vec3<f32>) -> @builtin(position) vec4<f32> {
    let p = vec4<f32>(pos, 1.0);
    return vec4<f32>(dot(u.l0, p), dot(u.l1, p), dot(u.l2, p), 1.0);
}
