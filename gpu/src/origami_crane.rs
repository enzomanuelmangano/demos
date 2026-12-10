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
use origami::live::Live;
use origami::paper::Params;
use origami::play::{smooth, stood, Scene};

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
    /// The paper simulated as it is drawn (`origami::live`), folded up to this step (0: the
    /// baked motion).
    live: usize,
}

impl Default for View {
    fn default() -> Self {
        View { at: 0.0, yaw: 20.0, pitch: 42.0, zoom: 1.0, gap: 0.00015, auto: true, lift: 0.0, debug: 0.0, live: 0 }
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
            "n" => v.live = if n >= 1.0 { n as usize } else { 9 },
            _ => {}
        }
    }
    v
}


/// How long the paper takes to arrive when the demo opens.
const ARRIVE_MS: f64 = 1400.0;
/// Degrees the paper turns per point of sideways drag.
const ORBIT: f64 = 0.3;
/// How fast the paper gathers and loses speed on the fold's clock, per second squared.
const GATHER: f64 = 7.0;

#[derive(Default)]
struct OrigamiCrane {
    view: View,
    lab: bool,
    /// The demo's own place in the fold (the lab's comes from its URL), and its speed on the fold's clock, seconds per second.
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
    /// The simulated paper, and when it finished its step (it rests a moment before the next).
    live: Option<Live>,
    rested_ms: Option<f64>,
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
    /// Seconds into the whole fold at `at`: each step takes its own time (the bake's `pace`),
    /// the last one up to its half, where the crane is done.
    fn seconds(&self, at: f64) -> f64 {
        let pace = self.pace();
        let step = (at.floor().max(0.0) as usize).min(pace.len() - 1);
        let span = if step + 1 == pace.len() { 0.5 } else { 1.0 };
        pace[..step].iter().sum::<f64>() + (at - step as f64).min(span) / span * pace[step]
    }

    /// The point of the fold `seconds` in: the inverse of `seconds`.
    fn unclock(&self, seconds: f64) -> f64 {
        let pace = self.pace();
        let mut left = seconds.max(0.0);
        for (step, &p) in pace.iter().enumerate() {
            let span = if step + 1 == pace.len() { 0.5 } else { 1.0 };
            if left <= p || step + 1 == pace.len() {
                return step as f64 + (left / p).min(1.0) * span;
            }
            left -= p;
        }
        self.end()
    }

    fn pace(&self) -> Vec<f64> {
        match &self.scene {
            Some(scene) if scene.pace.len() == scene.crane.steps.len() => scene.pace.clone(),
            _ => vec![1.2; self.steps()],
        }
    }

    /// Moves the demo's fold on by `dt` seconds toward the step the arrows asked for; whether
    /// it is still moving. The paper runs on the fold's own clock at one second a second, so
    /// a big fold takes longer than a small one; it gathers speed and eases to a stop, and each
    /// step eases in and out within itself, so a run of steps is one fold after another.
    fn advance(&mut self, dt: f64) -> bool {
        let (now, aim) = (self.seconds(self.at), self.seconds(self.goal.clamp(0.0, self.end())));
        let left = aim - now;
        if left.abs() < 1e-6 && self.speed.abs() < 1e-3 {
            self.speed = 0.0;
            return false;
        }
        // as fast as the clock, slower when it must stop in time
        let want = left.signum() * (2.0 * GATHER * left.abs()).sqrt().min(1.0);
        let step = GATHER * dt;
        self.speed += (want - self.speed).clamp(-step, step);
        let next = now + self.speed * dt;
        let next = if (next - aim) * (now - aim) <= 0.0 { self.speed = 0.0; aim } else { next };
        self.at = self.unclock(next);
        true
    }

    /// Tells the page which step the paper is in, and ticks as a state goes by.
    fn announce(&mut self) {
        let Some(scene) = &self.scene else { return };
        let steps = scene.crane.steps.len();
        // the step the arrows asked for, said as they are pressed so the words move with the
        // paper (the finished crane is one more thing to say, past the last step)
        let step = (self.goal.round().max(0.0) as usize).min(steps);
        if self.said == Some(step) {
            return;
        }
        if self.said.is_some() {
            self.posted.push("haptic:selection".into());
        }
        self.said = Some(step);
        if step == steps {
            self.posted.push("step:Orizuru|The paper crane".into());
            return;
        }
        let mut title = scene.crane.steps[step].name.to_string();
        title[..1].make_ascii_uppercase();
        self.posted.push(format!("step:{} / {}|{title}", step + 1, steps));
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
        self.scene.get_or_insert_with(|| Scene::new(BAKE));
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
        let clock = if view.live > 0 {
            // the paper folds itself, one step after another, then starts again
            let live = self.live.get_or_insert_with(|| Live::new(0.16, Params::default()));
            match self.rested_ms {
                Some(since) if frame.now_ms - since > 600.0 => {
                    self.rested_ms = None;
                    if live.step + 1 < view.live.min(live.crane.steps.len()) {
                        let next = live.step + 1;
                        live.begin(next);
                    } else {
                        *live = Live::new(0.16, Params::default());
                    }
                }
                Some(_) => {}
                None => {
                    if live.tick(1.0 / 60.0) {
                        self.rested_ms = Some(frame.now_ms);
                    }
                }
            }
            live.vertices(&mut self.vertices);
            view.yaw = if live.turned { 160.0 } else { 20.0 };
            view.zoom *= 0.6;
            1e3
        } else {
            scene.vertices(view.at, view.gap, view.lift as f32, &mut self.vertices)
        };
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
        view.auto || moving || view.live > 0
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
    // held still against the paper's motion: the size in steps of a quarter octave and the
    // centre on the texel grid, or the texels slide over the paper every frame and the edges
    // of its layers shimmer
    let reach = 2f32.powf((reach.max(1e-3).log2() * 4.0).ceil() / 4.0);
    let (half, deep) = (reach * 1.08, reach * 1.6);
    let texel = 2.0 * half / SHADOW as f32;
    let snap = |axis: [f32; 3]| {
        let at = dot(axis, centre);
        ((at / texel).round() * texel - at, axis)
    };
    let ((dr, r), (du, up)) = (snap(r), snap(up));
    let centre = [centre[0] + dr * r[0] + du * up[0], centre[1] + dr * r[1] + du * up[1], centre[2] + dr * r[2] + du * up[2]];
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
