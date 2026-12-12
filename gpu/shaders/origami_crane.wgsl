// Origami crane: the folded sheet as a mesh, lit as paper on a table. One side dyed, the other
// white; a key light with soft shadows that harden at contact, light through single sheets,
// fibres, and creases that stay marked.
struct Uniforms {
    // The view-projection matrix, by rows.
    m0: vec4<f32>,
    m1: vec4<f32>,
    m2: vec4<f32>,
    m3: vec4<f32>,
    // The light's orthographic view, by rows (clip xy, depth 0..1).
    l0: vec4<f32>,
    l1: vec4<f32>,
    l2: vec4<f32>,
    // The eye (xyz).
    eye: vec4<f32>,
    // The key light's direction, toward the light (xyz).
    light: vec4<f32>,
    // Canvas size in device pixels, scale, whether the target encodes sRGB itself.
    canvas: vec4<f32>,
    // Shadow map: texels across, world depth it spans, world width it spans; w: the time on the states' clock.
    shadow: vec4<f32>,
    // What the camera looks at (xyz) and the paper's reach from it.
    focus: vec4<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var shadow_map: texture_depth_2d;

struct In {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    // Paper xy, how deep in the stack (0 top .. 1 bottom), 1 for the table.
    @location(2) paper: vec4<f32>,
    // Distance on the paper to the four nearest creases, and the state each is made in.
    @location(3) crease: vec4<f32>,
    @location(4) born: vec4<f32>,
};

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) paper: vec4<f32>,
    @location(3) crease: vec4<f32>,
    @location(4) @interpolate(flat) born: vec4<f32>,
};

@vertex
fn vs(v: In) -> Out {
    let p = vec4<f32>(v.pos, 1.0);
    var o: Out;
    o.clip = vec4<f32>(dot(u.m0, p), dot(u.m1, p), dot(u.m2, p), dot(u.m3, p));
    // (a mark of the page, drawn over the scene: its place is already on the screen)
    if (v.paper.w > 1.5) { o.clip = vec4<f32>(v.pos.xy, 0.0, 1.0); }
    o.world = v.pos;
    o.normal = v.normal;
    o.paper = v.paper;
    o.crease = v.crease;
    o.born = v.born;
    return o;
}

fn to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn hash(p: vec2<f32>) -> f32 {
    var q = fract(vec3<f32>(p.xyx) * 0.1031);
    q = q + dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let s = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2<f32>(1.0, 0.0)), s.x), mix(hash(i + vec2<f32>(0.0, 1.0)), hash(i + vec2<f32>(1.0, 1.0)), s.x), s.y);
}

// Paper fibres: long thin streaks in a few directions over a fine grain, 0..1 around 0.5.
fn fibres(p: vec2<f32>) -> f32 {
    let a = noise(vec2<f32>(p.x * 300.0 + p.y * 40.0, p.y * 26.0 - p.x * 3.0));
    let b = noise(vec2<f32>(p.y * 260.0 - p.x * 70.0, p.x * 22.0 + p.y * 6.0));
    let g = noise(p * 520.0);
    let cloud = noise(p * 9.0);
    return 0.3 * a + 0.3 * b + 0.2 * g + 0.2 * cloud;
}

fn ign(p: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(p, vec2<f32>(0.06711056, 0.00583715))));
}

fn light_space(p: vec3<f32>) -> vec3<f32> {
    let q = vec4<f32>(p, 1.0);
    return vec3<f32>(dot(u.l0, q) * 0.5 + 0.5, 0.5 - dot(u.l1, q) * 0.5, dot(u.l2, q));
}

fn tap(uv: vec2<f32>) -> f32 {
    let n = i32(u.shadow.x);
    let t = clamp(vec2<i32>(uv * u.shadow.x), vec2<i32>(0), vec2<i32>(n - 1));
    return textureLoad(shadow_map, t, 0);
}

// How much of the key light reaches `p` (0 none .. 1 all): the shadow is sharp where the paper
// that casts it is close and soft where it is far, as under a light of some size. `spread`
// widens it (for the sky's share of the light).
fn lit(p: vec3<f32>, frag: vec2<f32>, spread: f32) -> f32 {
    let s = light_space(p);
    if (s.x <= 0.0 || s.x >= 1.0 || s.y <= 0.0 || s.y >= 1.0 || s.z >= 0.999) { return 1.0; }
    let texel = 1.0 / u.shadow.x;
    let bias = 0.0025 / u.shadow.y;
    let turn = ign(frag) * 6.2831853;
    // what stands between the point and the light, and how far it is
    let search = (0.06 * spread + 0.01) / u.shadow.z;
    var sum = 0.0;
    var count = 0.0;
    for (var i = 0; i < 12; i = i + 1) {
        let r = sqrt((f32(i) + 0.5) / 12.0);
        let a = f32(i) * 2.3999632 + turn;
        let d = tap(s.xy + vec2<f32>(cos(a), sin(a)) * r * search);
        if (d < s.z - bias) { sum = sum + d; count = count + 1.0; }
    }
    if (count < 0.5) { return 1.0; }
    let gap = (s.z - sum / count) * u.shadow.y;
    let radius = max(gap * (0.11 * spread) / u.shadow.z, 1.3 * texel);
    var through = 0.0;
    for (var i = 0; i < 24; i = i + 1) {
        let r = sqrt((f32(i) + 0.5) / 24.0);
        let a = f32(i) * 2.3999632 + turn * 1.7;
        let d = tap(s.xy + vec2<f32>(cos(a), sin(a)) * r * radius);
        through = through + step(s.z - bias, d);
    }
    return through / 24.0;
}

// The same, roughly: eight taps over a fixed width, no search for what casts the shadow. For
// the light that is soft anyway (the sky's share, and what glows through a sheet), at a
// quarter of the cost.
fn wide(p: vec3<f32>, frag: vec2<f32>, spread: f32) -> f32 {
    let s = light_space(p);
    if (s.x <= 0.0 || s.x >= 1.0 || s.y <= 0.0 || s.y >= 1.0 || s.z >= 0.999) { return 1.0; }
    let bias = 0.0025 / u.shadow.y;
    let turn = ign(frag) * 6.2831853;
    let radius = (0.035 * spread + 0.006) / u.shadow.z;
    var through = 0.0;
    for (var i = 0; i < 8; i = i + 1) {
        let r = sqrt((f32(i) + 0.5) / 8.0);
        let a = f32(i) * 2.3999632 + turn;
        through = through + step(s.z - bias, tap(s.xy + vec2<f32>(cos(a), sin(a)) * r * radius));
    }
    return through / 8.0;
}

const KEY: vec3<f32> = vec3<f32>(3.0, 2.86, 2.62);
const SKY: vec3<f32> = vec3<f32>(0.50, 0.56, 0.66);
const TABLE: vec3<f32> = vec3<f32>(0.62, 0.60, 0.56);

fn finish(c: vec3<f32>, frag: vec2<f32>) -> vec4<f32> {
    // a soft shoulder, then the eye's curve, then a grain of dither against banding
    var o = vec3<f32>(1.0) - exp(-c * 1.15);
    if (u.canvas.w < 0.5) { o = to_srgb(o); }
    o = o + (ign(frag + vec2<f32>(17.0, 3.0)) - 0.5) / 255.0;
    return vec4<f32>(o, 1.0);
}

@fragment
fn fs(i: Out, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    let l = normalize(u.light.xyz);
    let view = normalize(u.eye.xyz - i.world);
    let frag = i.clip.xy;
    // how much paper a pixel covers across each crease (taken here, before any branch)
    let pixel = fwidth(i.crease);
    // how the paper and the distances to the creases change across the pixel (for the dashes
    // of the fold to make: which way each crease runs on the paper)
    let px = dpdx(i.paper.xy);
    let py = dpdy(i.paper.xy);
    let cx = dpdx(i.crease);
    let cy = dpdy(i.crease);
    // (and the table's: Chrome's compiler refuses a derivative taken after a branch on a
    // varying, and the page would stay black on the web)
    let ruled = vec2<f32>(i.world.x + i.world.y, i.world.x - i.world.y) * 0.70710678;
    let ruled_px = max(fwidth(ruled), vec2<f32>(1e-5));
    let round_px = max(fwidth(length(i.world.xy)), 1e-5);
    if (i.paper.w > 1.5) {
        // a dot of the paginator: a capsule, from its centre in points (paper.xy), its half
        // size (crease.xy) and its opacity (crease.z)
        let half = i.crease.xy;
        let r = min(half.x, half.y);
        let q = abs(i.paper.xy) - (half - vec2<f32>(r));
        let sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
        let a = clamp(0.5 - sd * u.canvas.z, 0.0, 1.0) * i.crease.z;
        var ink = vec3<f32>(0.118, 0.110, 0.094);
        if (u.canvas.w > 0.5) { ink = pow(ink, vec3<f32>(2.2)); }
        return vec4<f32>(ink, a);
    }
    if (i.paper.w < 0.5 && i.crease.y > 150.0 && i.crease.y < 250.0) {
        // the shade under a layer's edge: dark at the edge, gone at its far side
        let a = i.crease.z * i.crease.z * 0.11;
        return vec4<f32>(vec3<f32>(0.015, 0.012, 0.012), a);
    }
    if (u.light.w > 0.5) { return vec4<f32>(i.paper.w, i.paper.z, fract(i.crease.x), 1.0); }
    if (i.paper.w > 0.5) {
        // the table: a white drawing sheet, ruled in fine ink. The rules run along the paper's
        // own edges (the square lies on them before the first fold), eight to its side, every
        // fourth one stronger; a circle passes through its corners and a small cross marks its
        // centre. They are drawn a pixel wide wherever they are, and thin out with distance.
        let d = length(i.world.xy - u.focus.xy) / max(u.focus.w, 0.1);
        let q = ruled;
        let cell = 0.35355339;
        let px = ruled_px;
        let minor = abs(fract(q / cell - 0.5) - 0.5) * cell / px;
        let major = abs(fract(q / (cell * 4.0) - 0.5) - 0.5) * cell * 4.0 / px;
        let fine = 1.0 - smoothstep(0.0, 1.1, min(minor.x, minor.y));
        let bold = 1.0 - smoothstep(0.0, 1.3, min(major.x, major.y));
        // (rules closer together than a few pixels would shimmer: they fade first)
        let room = min(cell / px.x, cell / px.y);
        let near = exp(-d * d * 0.02);
        let r = length(i.world.xy);
        let rpx = round_px;
        let ring = 1.0 - smoothstep(0.0, 1.3, abs(r - 2.0) / rpx);
        let arm = min(abs(q.x), abs(q.y)) / min(px.x, px.y);
        let cross = (1.0 - smoothstep(0.0, 1.3, arm)) * (1.0 - smoothstep(0.16, 0.18, max(abs(q.x), abs(q.y))));
        let drawn = max(max(fine * 0.2 * smoothstep(5.0, 14.0, room), bold * 0.36 * smoothstep(1.5, 5.0, room)) * near, max(ring * 0.4 * near, cross * 0.5));
        // (the rules stand back where the page writes: under its words at the top and its
        // controls at the bottom)
        let down = frag.y / u.canvas.y;
        let ink = drawn * smoothstep(0.14, 0.32, down) * (1.0 - smoothstep(0.80, 0.89, down));
        // lit evenly, like a sheet under a studio light: the paper's shadow is all that shades it
        let key = lit(i.world, frag, 1.0);
        let sky = wide(i.world, frag, 9.0);
        let shade = (0.82 + 0.18 * key) * (0.93 + 0.07 * sky);
        let sheet = mix(vec3<f32>(0.80, 0.83, 0.90), vec3<f32>(1.0), shade) * 0.88 * shade;
        let c = mix(sheet, vec3<f32>(0.26, 0.31, 0.44) * shade, ink);
        // (the curve `finish` puts on the paper's light is undone here: the sheet is a flat white)
        return finish(-log(vec3<f32>(1.0) - min(c, vec3<f32>(0.97))) / 1.15, frag);
    }
    // the mesh is wound counter-clockwise on the paper's dyed side
    var n = normalize(i.normal);
    if (!front) { n = -n; }
    let weave = fibres(i.paper.xy);
    let dyed = vec3<f32>(0.50, 0.04, 0.055);
    var base = select(vec3<f32>(0.86, 0.85, 0.80), dyed, front);
    // the crane's back (the strip that closes the body between the wings) is dyed whichever way it faces
    if (i.crease.y > 250.0 && i.crease.y < 500.0) { base = dyed; }
    // the spine of a fold (the strip joining two faces a layer or more apart) is the paper's
    // cut edge seen from the side: one colour whichever way it faces, so the spines of layers
    // folded on the same line do not flicker white and red against each other
    let spine = i.crease.y > 500.0;
    if (spine) { base = vec3<f32>(0.38, 0.03, 0.04); }
    base = base * (1.0 + 0.22 * (weave - 0.5));
    // a crease breaks the fibres: a light, slightly rough line that stays when the paper opens
    // (each crease appears as the step that makes it goes by)
    let made = select(clamp(vec4<f32>(u.shadow.w) - (i.born - vec4<f32>(1.0)), vec4<f32>(0.0), vec4<f32>(1.0)), vec4<f32>(0.0), spine);
    // a line thinner than a pixel is drawn a pixel wide and fainter, as much ink as before, so
    // it does not crawl as the paper moves under the pixels
    let width = max(vec4<f32>(0.006), pixel * 0.9);
    let lines = made * exp(-i.crease * i.crease / (width * width)) * (vec4<f32>(0.006) / width);
    let halos = made * exp(-i.crease / 0.03);
    let line = max(max(lines.x, lines.y), max(lines.z, lines.w));
    let halo = max(max(halos.x, halos.y), max(halos.z, halos.w));
    base = mix(base, base * 1.25 + vec3<f32>(0.05), line * 0.55) * (1.0 - 0.10 * halo * (1.0 - line));
    // the creases the next fold makes are pencilled on the paper as it waits for it, and go as
    // the fold makes them (they come in over the end of the fold before)
    let ahead = i.born - vec4<f32>(1.0) - vec4<f32>(u.shadow.w);
    let due = select((vec4<f32>(1.0) - made) * (vec4<f32>(1.0) - smoothstep(vec4<f32>(0.0), vec4<f32>(0.3), ahead)), vec4<f32>(0.0), spine);
    // The fold to make is a dashed line, no thicker than a crease, its dashes walking slowly
    // along it. A crease's distance grows straight away from it, so the way the distance
    // changes over the paper gives the crease's direction, and the paper's place along that
    // direction is where on the line a point is.
    let det = px.x * py.y - px.y * py.x;
    let safe = select(det, 1.0, abs(det) < 1e-12);
    let gx = (cx * py.y - cy * px.y) / safe;
    let gy = (cy * px.x - cx * py.x) / safe;
    let len = max(sqrt(gx * gx + gy * gy), vec4<f32>(1e-6));
    // (the distance grows away from the crease on both of its sides, so the direction found
    // points one way on one side and the other way on the other: it is turned to point
    // rightward on the paper, or up if the crease is upright, and the dashes then walk one
    // way along the whole line)
    let tx = -gy / len;
    let ty = gx / len;
    let turned = (tx < vec4<f32>(-1e-4)) | ((abs(tx) <= vec4<f32>(1e-4)) & (ty < vec4<f32>(0.0)));
    let along = (i.paper.x * tx + i.paper.y * ty) * select(vec4<f32>(1.0), vec4<f32>(-1.0), turned);
    // Each dash is a capsule: a stroke two points wide with round ends, its edge one pixel
    // of antialiasing and nothing softer (a soft line reads as out of focus).
    let period = 0.11;
    let run = 0.062;
    let r = max(vec4<f32>(0.0085), pixel * 0.8);
    let place = fract(along / period - u.eye.w * 0.4) * period;
    let past = max(abs(place - vec4<f32>(run * 0.5)) - (vec4<f32>(run * 0.5) - r), vec4<f32>(0.0));
    let sd = sqrt(past * past + i.crease * i.crease) - r;
    // (where a pixel lies across two triangles the change it sees is not one crease's: a
    // true distance changes by one for one, and what does not is left out)
    let sound = vec4<f32>(1.0) - smoothstep(vec4<f32>(0.12), vec4<f32>(0.3), abs(len - vec4<f32>(1.0)));
    let marks = due * sound * clamp(vec4<f32>(0.5) - sd / max(pixel, vec4<f32>(1e-6)), vec4<f32>(0.0), vec4<f32>(1.0));
    let mark = max(max(marks.x, marks.y), max(marks.z, marks.w));
    // (chalk on the dyed side, graphite on the white one: either way it stands out)
    base = mix(base, select(vec3<f32>(0.10, 0.12, 0.19), vec3<f32>(0.98, 0.96, 0.92), front), mark * select(0.8, 0.92, front));

    let ndl = dot(n, l);
    let towards = i.world + n * 0.006;
    let direct = max(ndl, 0.0) * lit(towards, frag, 1.0);
    // light on the other side of a single sheet glows through it
    let glow = max(-ndl, 0.0) * wide(i.world - n * 0.006, frag, 1.0) * (1.0 - i.paper.z * 0.7);
    let open = 0.62 + 0.38 * wide(towards, frag, 9.0);
    let up = 0.5 + 0.5 * n.z;
    let ambient = mix(vec3<f32>(0.66, 0.65, 0.64), SKY * 1.25, up) * open;
    let h = normalize(l + view);
    let sheen = pow(max(dot(n, h), 0.0), 24.0) * 0.05 * direct;
    let through = select(vec3<f32>(0.46, 0.07, 0.07), vec3<f32>(0.68, 0.24, 0.24), front);
    let c = base * (KEY * direct + ambient) + through * KEY * glow * 0.30 + KEY * sheen;
    return finish(c * 0.36, frag);
}
