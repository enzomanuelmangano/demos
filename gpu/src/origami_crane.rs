//! Origami crane: a square of paper folded into the traditional crane (orizuru), step by step.
//!
//! The geometry is the `origami` crate's: exact flat states from reflections, and the motion
//! between them from a kinematic guess corrected into inextensible paper. Each step is solved
//! once, the first time it is shown, and kept as frames; a draw interpolates two of them.
//!
//! One input, a string: empty plays the demo; otherwise it is a lab view, tokens joined by `_`
//! (`s9.5` step 9 half way, `y24` yaw, `p38` pitch, `z1.2` zoom, `g4` layer gap in thousandths,
//! `a` auto-play), so a URL fixes exactly what is drawn.

use exact_gpu::wgpu;
use exact_gpu::{Frame, InputEvent, PointerPhase, Surface, SurfaceError, Value};
use origami::crane::{check, crane, Crane, Shape, FRAMES, SCALE};
use origami::mesh::Model;

use crate::{gfx, shaders};
use shaders::origami_crane::{entry, module, Uniforms, GROUP_0, SHADOW_MAP, U};
use shaders::origami_crane_shadow as caster;

const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
/// The paper's motion, solved ahead (packages/origami/examples/bake.rs writes it).
static BAKE: &[u8] = include_bytes!("origami_crane.bake");
/// Floats per vertex: position, normal, (paper xy, depth in the stack, 1 on the table), distance to four creases, the state each was made in.
const STRIDE: usize = 18;
/// Texels across the shadow map.
const SHADOW: u32 = 2048;

/// The share of a step a turn of the paper takes.
const TURN: f64 = 0.3;

fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// The demo's surface.
pub fn surface() -> Box<dyn Surface> {
    Box::new(OrigamiCrane::default())
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct View {
    /// Step and progress through it: 9.5 is half way through step 9.
    at: f64,
    yaw: f64,
    pitch: f64,
    zoom: f64,
    /// Space between layers of the stack, model units.
    gap: f64,
    auto: bool,
    /// How far above the table the paper is held.
    lift: f64,
    /// A debug view of the shader (0 none).
    debug: f32,
}

impl Default for View {
    fn default() -> Self {
        View { at: 0.0, yaw: 20.0, pitch: 42.0, zoom: 1.0, gap: 0.0035, auto: true, lift: 0.0, debug: 0.0 }
    }
}

fn parse(spec: &str) -> View {
    let mut v = View { auto: false, ..View::default() };
    for token in spec.split('_').filter(|t| !t.is_empty()) {
        let (key, value) = token.split_at(1);
        let n: f64 = value.parse().unwrap_or(0.0);
        match key {
            "s" => v.at = n,
            "y" => v.yaw = n,
            "p" => v.pitch = n,
            "z" => v.zoom = n.max(0.05),
            "g" => v.gap = n / 1000.0,
            "a" => v.auto = true,
            "d" => v.debug = n as f32,
            _ => {}
        }
    }
    v
}

struct Scene {
    crane: Crane,
    model: Model,
    /// `[step][frame][vertex]`.
    baked: Vec<Vec<Vec<[f32; 3]>>>,
    /// For each triangle, the distance from each of its vertices to the four creases of its
    /// face nearest to it, on the paper, and the state each crease is first folded in.
    crease: Vec<([[f32; 4]; 3], [f32; 4])>,
    /// The state each hinge is first folded in.
    born: Vec<f32>,
    /// What the camera frames: a centre and the paper's reach from it.
    fit: ([f32; 3], f32),
}

impl Scene {
    fn new() -> Scene {
        let crane = crane(Shape::default());
        let model = Model::build(&crane.sheet);
        let word = |i: usize| u32::from_le_bytes([BAKE[i], BAKE[i + 1], BAKE[i + 2], BAKE[i + 3]]);
        assert!(
            &BAKE[..4] == b"ORIG" && (word(4), word(8), word(12), word(16)) == (model.paper.len() as u32, crane.steps.len() as u32, FRAMES as u32, check(&model)),
            "origami_crane.bake is not this crane's: bake it again (packages/origami/examples/bake.rs)"
        );
        let mut samples = BAKE[20..].chunks_exact(2).map(|b| (f64::from(i16::from_le_bytes([b[0], b[1]])) / SCALE) as f32);
        let mut vertex = || [samples.next().unwrap(), samples.next().unwrap(), samples.next().unwrap()];
        let baked: Vec<Vec<Vec<[f32; 3]>>> = (0..crane.steps.len()).map(|_| (0..=FRAMES).map(|_| (0..model.paper.len()).map(|_| vertex()).collect()).collect()).collect();
        // a crease exists from the first state its two faces are folded on each other in
        let born: Vec<f32> = model.hinges.iter().map(|h| (0..model.states).find(|&s| !model.iso[s][h.fa as usize].near(&model.iso[s][h.fb as usize])).map_or(1e3, |s| s as f32)).collect();
        let mut lines: Vec<Vec<([f64; 2], [f64; 2], f32)>> = vec![Vec::new(); model.faces];
        for (h, &born) in model.hinges.iter().zip(&born).filter(|(h, _)| h.fa != h.fb) {
            let line = (model.paper[h.p as usize], model.paper[h.q as usize], born);
            lines[h.fa as usize].push(line);
            lines[h.fb as usize].push(line);
        }
        let far = |p: [f64; 2], (a, b, _): ([f64; 2], [f64; 2], f32)| {
            let (d, v) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
            (d[0] * v[1] - d[1] * v[0]).abs() / (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-12)
        };
        let crease = model.tris.iter().zip(&model.tri_face).map(|(tri, &face)| {
            let p = [model.paper[tri[0] as usize], model.paper[tri[1] as usize], model.paper[tri[2] as usize]];
            let centre = [(p[0][0] + p[1][0] + p[2][0]) / 3.0, (p[0][1] + p[1][1] + p[2][1]) / 3.0];
            let mut near = lines[face as usize].clone();
            near.sort_by(|a, b| far(centre, *a).total_cmp(&far(centre, *b)));
            let d = |v: usize| std::array::from_fn(|k| near.get(k).map_or(1e3, |line| far(p[v], *line) as f32));
            ([d(0), d(1), d(2)], std::array::from_fn(|k| near.get(k).map_or(1e3, |line| line.2)))
        }).collect();
        Scene { crane, model, baked, crease, born, fit: ([0.0; 3], 1.0) }
    }

    /// The mesh at `at`, as vertex floats (three vertices per triangle).
    /// Returns the time on the states' clock (state `n` is reached at `n`).
    fn vertices(&mut self, at: f64, gap: f64, lift: f32, out: &mut Vec<f32>) -> f32 {
        let steps = self.crane.steps.len();
        let at = at.clamp(0.0, steps as f64);
        let step = (at.floor() as usize).min(steps - 1);
        let whole = at - step as f64;
        // the folds on the back are made with the paper turned over: the turn takes the start of the step
        let back = |i: usize| self.crane.steps[i].back;
        let turns = back(step) != (step > 0 && back(step - 1));
        let (turn, t) = if turns { (smooth((whole / TURN).min(1.0)), ((whole - TURN) / (1.0 - TURN)).max(0.0)) } else { (0.0, whole) };
        let turned = (if step > 0 && back(step - 1) { 1.0 } else { 0.0 } + turn) * std::f64::consts::PI;
        // the last step stands the crane up, then its wings come down to level (half way through
        // the step); the two overlap a little, so it reads as one gesture
        let last = step + 1 == steps;
        let stand = if last { stood(t) * std::f64::consts::FRAC_PI_2 } else { 0.0 };
        let eased = if last && t <= 0.5 { 0.5 * smooth(((t / 0.5 - 0.3) / 0.7).clamp(0.0, 1.0)) } else { t * t * (3.0 - 2.0 * t) };
        let f = eased * FRAMES as f64;
        let (i, w) = ((f.floor() as usize).min(FRAMES - 1), (f - f.floor().min((FRAMES - 1) as f64)) as f32);
        let (from, to) = (self.crane.steps[step].from, self.crane.steps[step].to);
        let frames = &self.baked[step];
        let x: Vec<[f32; 3]> = frames[i].iter().zip(&frames[i + 1]).map(|(a, b)| [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w, a[2] + (b[2] - a[2]) * w]).collect();
        let m = &self.model;
        let ((st, ct), (ss, cs)) = ((turned.sin() as f32, turned.cos() as f32), (stand.sin() as f32, stand.cos() as f32));
        // posed, and resting on the table (or `lift` above it)
        let pose = |x: &[[f32; 3]]| -> Vec<[f32; 3]> {
            let mut x: Vec<[f32; 3]> = x.iter().map(|p| {
                let q = [p[0] * ct + p[2] * st, p[1], -p[0] * st + p[2] * ct];
                [q[0], q[1] * cs - q[2] * ss, q[1] * ss + q[2] * cs]
            }).collect();
            let floor = x.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
            for p in &mut x {
                p[2] += lift - floor;
            }
            x
        };
        let mut x = pose(&x);
        // the camera frames the fold's two ends and glides between them, so paper in flight
        // does not push it around; the last step ends in the air, and is framed as it is
        let reach = |x: &[[f32; 3]]| {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in x {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
            (c, x.iter().map(|p| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt()).fold(1e-3, f32::max))
        };
        let (a, b) = (reach(&pose(&frames[0])), if step + 1 == steps { reach(&x) } else { reach(&pose(&frames[FRAMES])) });
        let e = if last { smooth((t / 0.5).min(1.0)) as f32 } else { eased as f32 };
        self.fit = ([a.0[0] + (b.0[0] - a.0[0]) * e, a.0[1] + (b.0[1] - a.0[1]) * e, a.0[2] + (b.0[2] - a.0[2]) * e], a.1 + (b.1 - a.1) * e);
        // paper has thickness: every face moves along its normal by its level in the stack, and
        // a strip along each crease joins the two faces it folds: the spine of the fold
        let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
        let add = |a: [f32; 3], b: [f32; 3]| [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
        let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let unit = |n: [f32; 3]| {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
            [n[0] / l, n[1] / l, n[2] / l]
        };
        let mut lift = vec![[0.0f32; 3]; m.faces];
        for (ti, tri) in m.tris.iter().enumerate() {
            let n = cross(sub(x[tri[1] as usize], x[tri[0] as usize]), sub(x[tri[2] as usize], x[tri[0] as usize]));
            let l = &mut lift[m.tri_face[ti] as usize];
            *l = add(*l, n);
        }
        let (lo, hi) = m.level[to].iter().chain(&m.level[from]).fold((0.0f64, 0.0f64), |(lo, hi), &l| (lo.min(l), hi.max(l)));
        let mut depth = vec![0.0f32; m.faces];
        for face in 0..m.faces {
            let level = m.level[from][face] + (m.level[to][face] - m.level[from][face]) * eased;
            depth[face] = ((hi - level) / (hi - lo).max(1.0)) as f32;
            // a face that turns over leaves one stack and lands in another: its offset passes through zero
            let side = |state: usize| if m.iso[state][face].flipped() { -1.0 } else { 1.0 } * m.level[state][face];
            let up = ((side(from) + (side(to) - side(from)) * eased) * gap) as f32;
            let n = unit(lift[face]);
            lift[face] = [n[0] * up, n[1] * up, n[2] * up];
        }
        // the stack rests on the table by its lowest layer, not by its middle
        let low = m.tris.iter().enumerate().flat_map(|(ti, t)| t.iter().map(move |&v| (ti, v as usize))).map(|(ti, v)| x[v][2] + lift[m.tri_face[ti] as usize][2]).fold(f32::MAX, f32::min);
        let rest = x.iter().map(|p| p[2]).fold(f32::MAX, f32::min) - low;
        for p in &mut x {
            p[2] += rest;
        }
        out.clear();
        let mut emit = |p: [[f32; 3]; 3], paper: [[f64; 2]; 3], depth: f32, (crease, born): ([[f32; 4]; 3], [f32; 4])| {
            let n = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            for k in 0..3 {
                out.extend_from_slice(&[p[k][0], p[k][1], p[k][2], n[0], n[1], n[2], paper[k][0] as f32, paper[k][1] as f32, depth, 0.0]);
                out.extend_from_slice(&crease[k]);
                out.extend_from_slice(&born);
            }
        };
        for (ti, tri) in m.tris.iter().enumerate() {
            let face = m.tri_face[ti] as usize;
            let v = |k: usize| tri[k] as usize;
            emit([add(x[v(0)], lift[face]), add(x[v(1)], lift[face]), add(x[v(2)], lift[face])], [m.paper[v(0)], m.paper[v(1)], m.paper[v(2)]], depth[face], self.crease[ti]);
        }
        for (h, &born) in m.hinges.iter().zip(&self.born) {
            let (p, q, fa, fb) = (h.p as usize, h.q as usize, h.fa as usize, h.fb as usize);
            let d = sub(lift[fa], lift[fb]);
            if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] < 1e-12 {
                continue;
            }
            let (pa, qa, pb, qb) = (add(x[p], lift[fa]), add(x[q], lift[fa]), add(x[p], lift[fb]), add(x[q], lift[fb]));
            let shade = (depth[fa] + depth[fb]) / 2.0;
            let spine = ([[0.0, 1e3, 1e3, 1e3]; 3], [born, 1e3, 1e3, 1e3]);
            emit([qa, pa, pb], [m.paper[q], m.paper[p], m.paper[p]], shade, spine);
            emit([qa, pb, qb], [m.paper[q], m.paper[p], m.paper[q]], shade, spine);
        }
        (from as f64 + t.min(1.0)) as f32
    }
}

/// How far the crane has stood up, through the first part of the last step's `t`.
fn stood(t: f64) -> f64 {
    smooth((t / 0.5 / 0.55).clamp(0.0, 1.0))
}

/// How long the paper takes to arrive when the demo opens.
const ARRIVE_MS: f64 = 1400.0;
/// Degrees the paper turns per point of sideways drag.
const ORBIT: f64 = 0.3;
/// The spring that carries the paper to the step the arrows asked for: stiffness, per second
/// squared. Critically damped, so it leaves at once, never overshoots and settles long and soft
/// (a fold takes about a second, most of it in the first third).
const FOLD: f64 = 30.0;

#[derive(Default)]
struct OrigamiCrane {
    view: View,
    lab: bool,
    /// The demo's own place in the fold (the lab's comes from its URL), and its speed, steps per second.
    at: f64,
    speed: f64,
    /// The step the arrows asked for (the step count is the finished crane).
    goal: f64,
    /// The turn a sideways drag has given the paper, degrees.
    orbit: f64,
    finger: Option<u32>,
    touched_ms: f64,
    stepped_ms: Option<f64>,
    /// When the demo first drew.
    born_ms: Option<f64>,
    /// The step last announced.
    said: Option<usize>,
    posted: Vec<String>,
    scene: Option<Scene>,
    started: Option<f64>,
    vertices: Vec<f32>,
    gpu: Option<Gpu>,
}

struct Gpu {
    format: wgpu::TextureFormat,
    generation: u32,
    size: (u32, u32),
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    mesh: wgpu::Buffer,
    capacity: u64,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    shadow: wgpu::TextureView,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_bind: wgpu::BindGroup,
}

type M4 = [[f32; 4]; 4];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut m = [[0.0; 4]; 4];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

/// The view-projection (rows) and the eye of an orbit camera looking at `target`.
fn camera(view: &View, target: [f32; 3], reach: f32, aspect: f32) -> (M4, [f32; 3]) {
    let (y, p) = ((view.yaw as f32).to_radians(), (view.pitch as f32).to_radians());
    let dist = 9.0;
    let dir = [p.cos() * y.sin(), -p.cos() * y.cos(), p.sin()];
    let eye = [target[0] + dir[0] * dist, target[1] + dir[1] * dist, target[2] + dir[2] * dist];
    let f = [-dir[0], -dir[1], -dir[2]];
    let norm = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let r = norm(cross(f, [0.0, 0.0, 1.0]));
    let up = cross(r, f);
    let look: M4 = [[r[0], r[1], r[2], -dot(r, eye)], [up[0], up[1], up[2], -dot(up, eye)], [-f[0], -f[1], -f[2], dot(f, eye)], [0.0, 0.0, 0.0, 1.0]];
    // the paper's reach from the target fills the narrower side at zoom 1
    let half_w = reach * 1.12 * aspect.max(1.0) / view.zoom as f32;
    let (near, far) = (1.0, 400.0);
    let sx = dist / half_w;
    let sy = sx * aspect;
    let proj: M4 = [[sx, 0.0, 0.0, 0.0], [0.0, sy, 0.0, 0.0], [0.0, 0.0, far / (near - far), near * far / (near - far)], [0.0, 0.0, -1.0, 0.0]];
    (mul(&proj, &look), eye)
}

impl OrigamiCrane {
    fn steps(&self) -> usize {
        self.scene.as_ref().map_or(17, |s| s.crane.steps.len())
    }

    /// Where the fold ends: half way through the last step, the wings level.
    fn end(&self) -> f64 {
        self.steps() as f64 - 0.5
    }

    /// Moves the demo's fold on by `dt` seconds; whether it is still moving.
    fn advance(&mut self, dt: f64) -> bool {
        let end = self.end();
        let rest = self.goal.clamp(0.0, end);
        let pull = -FOLD * (self.at - rest) - 2.0 * FOLD.sqrt() * self.speed;
        self.speed += pull * dt;
        self.at += self.speed * dt;
        if self.at <= 0.0 || self.at >= end {
            self.at = self.at.clamp(0.0, end);
        }
        if (self.at - rest).abs() < 5e-4 && self.speed.abs() < 5e-3 {
            (self.at, self.speed) = (rest, 0.0);
            return false;
        }
        true
    }

    /// Tells the page which step the paper is in, and ticks as a state goes by.
    fn announce(&mut self) {
        let Some(scene) = &self.scene else { return };
        let steps = scene.crane.steps.len();
        // (the finished crane is one more thing to say, past the last step)
        let step = if self.at > self.end() - 0.02 { steps } else { (self.at.floor() as usize).min(steps - 1) };
        if self.said == Some(step) {
            return;
        }
        if self.said.is_some() {
            self.posted.push("haptic:selection".into());
        }
        self.said = Some(step);
        if step == steps {
            self.posted.push("step:Orizuru  ·  the paper crane".into());
            return;
        }
        let mut title = scene.crane.steps[step].name.to_string();
        title[..1].make_ascii_uppercase();
        self.posted.push(format!("step:{} / {}  ·  {title}", step + 1, steps));
    }
}

impl Surface for OrigamiCrane {
    fn bind(&mut self, inputs: &[Value], _: Option<f64>) -> Result<(), SurfaceError> {
        let spec = inputs.first().and_then(|v| v.as_str()).unwrap_or("");
        self.lab = !spec.is_empty();
        self.view = if self.lab { parse(spec) } else { View::default() };
        if let Some(Value::Number(goal)) = inputs.get(1) {
            self.goal = goal.max(0.0);
        }
        Ok(())
    }

    fn opaque(&self) -> bool {
        true
    }

    fn wants_input(&self) -> bool {
        true
    }

    fn agent(&mut self, _request: &str) -> Option<String> {
        Some(format!("{{\"at\":{:.3},\"steps\":{}}}", self.view.at, self.scene.as_ref().map_or(0, |s| s.crane.steps.len())))
    }

    fn messages(&mut self) -> Vec<String> {
        crate::haptic::host(std::mem::take(&mut self.posted))
    }

    fn input(&mut self, event: &InputEvent) {
        if self.lab {
            return;
        }
        match *event {
            InputEvent::Pointer { id, phase, dx, at_ms, .. } => match phase {
                PointerPhase::Down => {
                    self.finger = Some(id);
                    self.touched_ms = at_ms;
                }
                PointerPhase::Move if self.finger == Some(id) => {
                    // a drag sideways turns the paper; the arrows fold it
                    self.orbit += f64::from(dx) * ORBIT;
                    self.touched_ms = at_ms;
                }
                PointerPhase::Up | PointerPhase::Cancel if self.finger == Some(id) => {
                    self.finger = None;
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn render(&mut self, frame: &Frame, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, format: wgpu::TextureFormat) -> bool {
        let size = frame.pixels();
        if self.gpu.as_ref().map(|g| (g.format, g.generation, g.size)) != Some((format, frame.shader_generation, size)) {
            self.gpu = Some(build(device, format, frame.shader_generation, size));
        }
        self.scene.get_or_insert_with(Scene::new);
        let mut moving = false;
        if !self.lab {
            let dt = self.stepped_ms.map_or(0.0, |t| ((frame.now_ms - t) / 1000.0).clamp(0.0, 0.05));
            self.stepped_ms = Some(frame.now_ms);
            // (in steps of at most 1/120 s, so the spring is the same at any frame rate)
            let pieces = (dt * 120.0).ceil().max(1.0);
            for _ in 0..pieces as usize {
                moving = self.advance(dt / pieces);
            }
            self.announce();
            if !moving {
                self.stepped_ms = None;
            }
            // the paper arrives: it comes down onto the table as the camera closes in and comes round,
            // most of the way in the first fifth of the time (the curve of cubic-bezier(0.19, 1, 0.22, 1))
            let age = (frame.now_ms - *self.born_ms.get_or_insert(frame.now_ms)) / ARRIVE_MS;
            let here = if age >= 1.0 { 1.0 } else { 1.0 - (2.0f64).powf(-10.0 * age.max(0.0)) };
            moving |= age < 1.0;
            self.view = View { at: self.at, yaw: 20.0 + self.orbit - 22.0 * (1.0 - here), pitch: 44.0 + 10.0 * (1.0 - here), zoom: 0.82 + 0.18 * here, lift: 0.9 * (1.0 - here), auto: false, ..View::default() };
        }
        let scene = self.scene.as_mut().unwrap();
        let steps = scene.crane.steps.len() as f64;
        let mut view = self.view;
        if view.auto {
            // each step folds in 1.6 s and rests 0.5 s; the whole tour loops
            let start = *self.started.get_or_insert(frame.now_ms);
            let beat = (frame.now_ms - start) / 2100.0;
            let whole = beat.rem_euclid(steps + 1.5);
            view.at = if whole >= steps { steps } else { whole.floor() + ((whole - whole.floor()) / (1600.0 / 2100.0)).min(1.0) };
        }
        // as the crane stands up the camera comes down and round to three quarters, where both
        // wings and the neck show
        let up = stood((view.at - (steps - 1.0)).max(0.0));
        view.yaw += 25.0 * up;
        view.pitch += 7.0 * up;
        let clock = scene.vertices(view.at, view.gap, view.lift as f32, &mut self.vertices);
        let fit = scene.fit;
        let paper = (self.vertices.len() / STRIDE) as u32;
        let (centre, reach) = bounds(&self.vertices);
        // the table, just under the paper
        let (far, under) = (150.0, -0.012);
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            self.vertices.extend_from_slice(&[centre[0] + x * far, centre[1] + y * far, under, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1e3, 1e3, 1e3, 1e3, 1e3, 1e3, 1e3, 1e3]);
        }
        let gpu = self.gpu.as_mut().unwrap();
        let bytes: &[u8] = bytes_of(&self.vertices);
        if gpu.capacity < bytes.len() as u64 {
            gpu.capacity = (bytes.len() as u64).next_power_of_two();
            gpu.mesh = device.create_buffer(&wgpu::BufferDescriptor { label: Some("origami crane mesh"), size: gpu.capacity, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        }
        queue.write_buffer(&gpu.mesh, 0, bytes);
        let aspect = size.0 as f32 / size.1 as f32;
        let (m, eye) = camera(&view, fit.0, fit.1, aspect);
        let light = unit3([-0.52, -0.30, 0.80]);
        let (l, span) = sun(light, centre, reach);
        let srgb = gfx::srgb_flag(format);
        let u = Uniforms {
            m0: m[0],
            m1: m[1],
            m2: m[2],
            m3: m[3],
            l0: l[0],
            l1: l[1],
            l2: l[2],
            eye: [eye[0], eye[1], eye[2], 0.0],
            light: [light[0], light[1], light[2], view.debug],
            canvas: [size.0 as f32, size.1 as f32, frame.scale, srgb],
            shadow: [SHADOW as f32, span[1], span[0], clock],
            focus: [fit.0[0], fit.0[1], fit.0[2], fit.1],
        };
        queue.write_buffer(&gpu.uniforms, 0, &u.bytes());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("origami crane shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &gpu.shadow, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&gpu.shadow_pipeline);
        pass.set_bind_group(0, &gpu.shadow_bind, &[]);
        pass.set_vertex_buffer(0, gpu.mesh.slice(0..bytes.len() as u64));
        pass.draw(0..paper, 0..1);
        drop(pass);
        // the sky above the table's far edge is the table's own far colour
        let haze = if srgb > 0.5 { 0.19 } else { 0.47 };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("origami crane"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &gpu.color,
                resolve_target: Some(target),
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: haze, g: haze, b: haze, a: 1.0 }), store: wgpu::StoreOp::Discard },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &gpu.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, &gpu.bind, &[]);
        pass.set_vertex_buffer(0, gpu.mesh.slice(0..bytes.len() as u64));
        pass.draw(0..paper + 6, 0..1);
        drop(pass);
        view.auto || moving
    }
}

fn unit3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
    [v[0] / l, v[1] / l, v[2] / l]
}

/// The light's orthographic view of the paper (three rows: clip x, clip y, depth 0..1), and
/// the world width and depth it spans.
fn sun(light: [f32; 3], centre: [f32; 3], reach: f32) -> ([[f32; 4]; 3], [f32; 2]) {
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let r = unit3(cross([0.0, 0.0, 1.0], light));
    let up = cross(light, r);
    let (half, deep) = (reach * 1.08, reach * 1.6);
    let row = |axis: [f32; 3], scale: f32, shift: f32| [axis[0] * scale, axis[1] * scale, axis[2] * scale, shift - dot(axis, centre) * scale];
    let away = [-light[0], -light[1], -light[2]];
    ([row(r, 1.0 / half, 0.0), row(up, 1.0 / half, 0.0), row(away, 0.5 / deep, 0.5)], [2.0 * half, 2.0 * deep])
}

/// The centre of the mesh's box and the farthest vertex from it.
fn bounds(vertices: &[f32]) -> ([f32; 3], f32) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in vertices.chunks_exact(STRIDE) {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let reach = vertices.chunks_exact(STRIDE).map(|v| ((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2) + (v[2] - c[2]).powi(2)).sqrt()).fold(0.0, f32::max);
    (c, reach.max(1e-3))
}

fn bytes_of(v: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding and any bit pattern of it is a valid sequence of bytes.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)) }
}

fn build(device: &wgpu::Device, format: wgpu::TextureFormat, generation: u32, size: (u32, u32)) -> Gpu {
    let shader = device.create_shader_module(module());
    let layout = device.create_bind_group_layout(&GROUP_0);
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor { label: Some("origami crane uniforms"), size: Uniforms::SIZE as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let shadow = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("origami crane shadow"),
            size: wgpu::Extent3d { width: SHADOW, height: SHADOW, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("origami crane"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry { binding: U.binding, resource: uniforms.as_entire_binding() }, wgpu::BindGroupEntry { binding: SHADOW_MAP.binding, resource: wgpu::BindingResource::TextureView(&shadow) }],
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
    let shadow_shader = device.create_shader_module(caster::module());
    let shadow_layout = device.create_bind_group_layout(&caster::GROUP_0);
    let shadow_bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("origami crane shadow"), layout: &shadow_layout, entries: &[wgpu::BindGroupEntry { binding: caster::U.binding, resource: uniforms.as_entire_binding() }] });
    let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("origami crane shadow"),
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("origami crane shadow"), bind_group_layouts: &[Some(&shadow_layout)], immediate_size: 0 })),
        vertex: wgpu::VertexState {
            module: &shadow_shader,
            entry_point: Some(caster::entry::VS),
            buffers: &[Some(wgpu::VertexBufferLayout { array_stride: (STRIDE * 4) as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes[..1] })],
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("origami crane"),
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("origami crane"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 })),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some(entry::VS),
            buffers: &[Some(wgpu::VertexBufferLayout { array_stride: (STRIDE * 4) as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(entry::FS), targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })], compilation_options: Default::default() }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::Less), stencil: Default::default(), bias: Default::default() }),
        multisample: wgpu::MultisampleState { count: SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
        multiview_mask: None,
        cache: None,
    });
    let layer = |label: &str, format: wgpu::TextureFormat| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let capacity = 1 << 16;
    let mesh = device.create_buffer(&wgpu::BufferDescriptor { label: Some("origami crane mesh"), size: capacity, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    Gpu { format, generation, size, pipeline, uniforms, bind, mesh, capacity, color: layer("origami crane colour", format), depth: layer("origami crane depth", DEPTH), shadow, shadow_pipeline, shadow_bind }
}
