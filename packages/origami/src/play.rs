//! Playing a baked fold: the paper's pose at any point of the sequence, with its thickness,
//! as triangles ready to draw. Shared by the demo surface and the native checks.

use crate::crane::{check, crane, Crane, Shape, BACK, FRAMES, FRONT, HEAD, NECK, SCALE, TAIL};
use crate::mesh::Model;

/// The share of a step a turn of the paper takes.
/// How far apart the two sides of the finished body stand at the top, model units.
const PUFF: f64 = 0.11;

pub const TURN: f64 = 0.3;
/// How wide the shade under a layer's edge is, model units.
const RIM: f64 = 0.05;
/// The share of the last step's motion that stands the crane up, before its wings come down.
pub const STAND: f64 = 0.2;

/// One thing done to the paper, between two points of the sequence where it rests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// The paper is turned over, before the step folded on its other side.
    Turn(usize),
    /// A step's fold.
    Fold(usize),
    /// The finished model is stood up.
    Stand,
    /// The finished crane is lifted, and beats its wings (not a fold: `Scene::flap` plays it).
    Fly,
}

pub fn smooth(t: f64) -> f64 {
    t * t * (3.0 - 2.0 * t)
}

/// A pose of the paper without thickness (`Scene::posed`): the model's vertices, the step it
/// is in, and how far through the step's motion and through the step it is.
pub struct Posed {
    pub x: Vec<[f32; 3]>,
    pub step: usize,
    pub eased: f64,
    pub t: f64,
    /// Which way the stack's up points, turned and stood as the pose is.
    pub up: [f32; 3],
    /// How far the paper is from lying still and flat on the table: 0 at rest between two
    /// steps, 1 while it is folding, being turned over, or off the table.
    pub astir: f64,
}

pub struct Scene {
    pub crane: Crane,
    pub model: Model,
    /// `[step][frame][vertex]`.
    pub baked: Vec<Vec<Vec<[f32; 3]>>>,
    /// For each triangle, the distance from each of its vertices to the four creases of its
    /// face nearest to it, on the paper, and the state each crease is first folded in.
    pub crease: Vec<([[f32; 4]; 3], [f32; 4])>,
    /// The state each hinge is first folded in.
    pub born: Vec<f32>,
    /// What the camera frames: a centre and the paper's reach from it.
    pub fit: ([f32; 3], f32),
    /// How far, and which way, each vertex moves off the plane as the body fills out at the
    /// end: the two sides of the body part at the top, where the wings pull them, and stay
    /// closed along their folded edges and at the bottom.
    pub puff: Vec<f32>,
    /// Seconds each step takes to play (`durations`), when the bake carries them.
    pub pace: Vec<f64>,
    /// The edges of the faces: for each, its triangle and which of the triangle's sides it is.
    /// Along them a layer's edge shades the layers under it (`vertices` fills `rim`).
    pub edges: Vec<(u32, u8)>,
    /// The shade under the edges of the layers, as triangles after the last `vertices`: drawn
    /// over the paper and the table. Paper has no thickness here, and a flap folded onto the
    /// rest, the same colour as the rest, would be only a line: the shade says what lies on what.
    pub rim: Vec<f32>,
    /// The crane's back: pairs of vertices (one of the front half, one of the back) along the
    /// crease the wings fold on, in order along it. The two halves of the body part there as it
    /// fills out, and a strip between them closes the gap (`vertices`): without it one looks
    /// down between the wings into the white inside of the body.
    pub back: Vec<(u32, u32)>,
    /// How far the wings are from level in the last step, as a share of that step's motion:
    /// below zero they are raised, above it lowered. The finished crane beats its wings with it.
    pub flap: f64,
}

impl Scene {
    pub fn new(bake: &[u8]) -> Scene {
        let crane = crane(Shape::default());
        let model = Model::build(&crane.sheet);
        let word = |i: usize| u32::from_le_bytes([bake[i], bake[i + 1], bake[i + 2], bake[i + 3]]);
        assert!(
            &bake[..4] == b"ORIG" && (word(4), word(8), word(12), word(16)) == (model.paper.len() as u32, crane.steps.len() as u32, FRAMES as u32, check(&model)),
            "the bake is not this crane's: bake it again (packages/origami/examples/bake.rs)"
        );
        let mut samples = bake[20..].chunks_exact(2).map(|b| (f64::from(i16::from_le_bytes([b[0], b[1]])) / SCALE) as f32);
        let mut vertex = || [samples.next().unwrap(), samples.next().unwrap(), samples.next().unwrap()];
        let mut baked: Vec<Vec<Vec<[f32; 3]>>> = (0..crane.steps.len()).map(|_| (0..=FRAMES).map(|_| (0..model.paper.len()).map(|_| vertex()).collect()).collect()).collect();
        // Paper a step leaves where it is does not move during it. The solved motion lets it
        // stray a little (it spreads its error over every face), and a little is many times the
        // space between two sheets: the layers of the stack that stays would slide over each
        // other and show through. So it is held exactly where the step finds it.
        for (step, frames) in crane.steps.iter().zip(&mut baked) {
            // (not in a reverse fold: there the paper that ends where it began opens like a
            // book on the way, and its motion is made exactly, not solved)
            // (nor in the collapse, where the whole sheet is turned to stand as it closes)
            if matches!(step.guess, crate::sim::Guess::Reverse { .. }) || step.name.starts_with("collapse") {
                continue;
            }
            let mut stays = vec![false; model.paper.len()];
            for (tri, &face) in model.tris.iter().zip(&model.tri_face) {
                if model.iso[step.from][face as usize].near(&model.iso[step.to][face as usize]) {
                    tri.iter().for_each(|&v| stays[v as usize] = true);
                }
            }
            let first = frames[0].clone();
            for frame in frames.iter_mut() {
                for v in (0..model.paper.len()).filter(|&v| stays[v]) {
                    frame[v] = first[v];
                }
            }
        }
        // after the frames, the seconds each step takes, if the bake was made with them
        let paced = 20 + crane.steps.len() * (FRAMES + 1) * model.paper.len() * 6;
        let pace: Vec<f64> = bake.get(paced..).unwrap_or(&[]).chunks_exact(4).take(crane.steps.len()).map(|b| f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))).collect();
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
        let shape = Shape::default();
        let last = crane.steps.len() - 1;
        let flat = model.flat(crane.steps[last].from);
        let mut side = vec![(false, false, false); model.paper.len()];
        for (t, tri) in model.tris.iter().enumerate() {
            let tags = model.tags[model.tri_face[t] as usize];
            for &v in tri {
                let e = &mut side[v as usize];
                e.0 |= tags & FRONT != 0;
                e.1 |= tags & BACK != 0;
                e.2 |= tags & (NECK | TAIL | HEAD) != 0;
            }
        }
        let puff = side.iter().zip(&flat).map(|(&(front, back, point), p)| {
            if point || front == back {
                return 0.0;
            }
            let rise = ((p[1] - shape.pivot) / (shape.wing - shape.pivot)).clamp(0.0, 1.0) as f32;
            if front { rise } else { -rise }
        }).collect();
        // the wings' crease, on each half of the body
        let along = |want_front: bool| {
            let mut line: Vec<u32> = (0..model.paper.len())
                .filter(|&v| {
                    let (front, back, point) = side[v];
                    !point && front != back && front == want_front && (flat[v][1] - shape.wing).abs() < 1e-6
                })
                .map(|v| v as u32)
                .collect();
            line.sort_by(|&a, &b| flat[a as usize][0].total_cmp(&flat[b as usize][0]));
            line
        };
        let (front, behind) = (along(true), along(false));
        // (each vertex of the front with the one of the back at the same place along the crease)
        let back = front.iter().filter_map(|&f| behind.iter().copied().find(|&b| (flat[b as usize][0] - flat[f as usize][0]).abs() < 1e-6).map(|b| (f, b))).collect();
        // a side of a triangle is an edge of its face when no other triangle of that face has it
        // (an edge two faces share, a crease, is kept once: folded flat, both would shade the
        // same place; open, either lies hidden under the other face)
        let mut edges = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (ti, tri) in model.tris.iter().enumerate() {
            for k in 0..3u8 {
                let (a, b) = (tri[k as usize], tri[(k as usize + 1) % 3]);
                let shared = model.tris.iter().enumerate().any(|(tj, other)| tj != ti && model.tri_face[tj] == model.tri_face[ti] && other.contains(&a) && other.contains(&b));
                if !shared && seen.insert((a.min(b), a.max(b))) {
                    edges.push((ti as u32, k));
                }
            }
        }
        Scene { crane, model, baked, crease, born, fit: ([0.0; 3], 1.0), puff, pace, edges, rim: Vec::new(), back, flap: 0.0 }
    }

    /// Seconds each step takes to play: a beat, plus time for how far the paper travels and
    /// for how much folds at once (written into the bake, `pace`).
    pub fn durations(&mut self) -> Vec<f64> {
        let creases = self.creases();
        self.travel().iter().zip(creases).map(|(t, c)| 0.35 + 0.2 * t + 0.025 * c as f64).collect()
    }

    /// How many creases each step folds or unfolds: how much happens at once in it.
    pub fn creases(&self) -> Vec<usize> {
        let m = &self.model;
        self.crane.steps.iter().map(|st| m.hinges.iter().filter(|h| h.fa != h.fb && (m.angle(st.from, h) - m.angle(st.to, h)).abs() > 1e-6).count()).collect()
    }

    /// How far the paper travels on screen in each step: the longest path any corner takes,
    /// in units of the paper's reach as framed. A step's time is made from it, so a fold that
    /// sweeps the whole sheet takes longer than a small one at the tip of the neck.
    pub fn travel(&mut self) -> Vec<f64> {
        let steps = self.crane.steps.len();
        let corners = self.model.tris.len() * 3;
        let (samples, stride) = (64usize, 18usize);
        let mut out = Vec::with_capacity(steps);
        let mut buf = Vec::new();
        for s in 0..steps {
            // the last step is shown to its half: the wings level, the crane done
            let span = if s + 1 == steps { 0.5 } else { 1.0 };
            let (mut prev, mut path) = (Vec::<[f32; 3]>::new(), vec![0.0f64; corners]);
            for k in 0..=samples {
                self.vertices(s as f64 + span * k as f64 / samples as f64, 0.0035, 0.0, &mut buf);
                let reach = self.fit.1.max(1e-3);
                let now: Vec<[f32; 3]> = (0..corners).map(|c| [buf[c * stride] / reach, buf[c * stride + 1] / reach, buf[c * stride + 2] / reach]).collect();
                if !prev.is_empty() {
                    for c in 0..corners {
                        let (p, q) = (now[c], prev[c]);
                        path[c] += f64::from(((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt());
                    }
                }
                prev = now;
            }
            out.push(path.iter().copied().fold(0.0, f64::max));
        }
        out
    }

    /// Whether the paper is turned over at the start of `step`.
    fn turns(&self, step: usize) -> bool {
        let back = |i: usize| self.crane.steps[i].back;
        back(step) != (step > 0 && back(step - 1))
    }

    /// Everything done to the paper, in order: for each act, the points of the sequence (`at`)
    /// it starts and ends on. The paper is at rest at every one of them, so a reader can stop
    /// there: a turn of the paper is its own act, and so is standing the crane up.
    pub fn plan(&self) -> Vec<(f64, f64, Act)> {
        let steps = self.crane.steps.len();
        let mut out = Vec::new();
        for step in 0..steps {
            let (s, mut from) = (step as f64, step as f64);
            if self.turns(step) {
                out.push((s, s + TURN, Act::Turn(step)));
                from = s + TURN;
            }
            if step + 1 == steps {
                out.push((from, s + STAND, Act::Stand));
                out.push((s + STAND, s + 0.5, Act::Fold(step)));
            } else {
                out.push((from, s + 1.0, Act::Fold(step)));
            }
        }
        out
    }

    /// The paper's pose at `at`, without thickness: where each vertex of the model is, turned
    /// and stood as the step has it and resting on the table (or `lift` above it). Sets `fit`.
    pub fn posed(&mut self, at: f64, lift: f32) -> Posed {
        let steps = self.crane.steps.len();
        let at = at.clamp(0.0, steps as f64);
        let step = (at.floor() as usize).min(steps - 1);
        let whole = at - step as f64;
        // the folds on the back are made with the paper turned over: the turn takes the start of the step
        let back = |i: usize| self.crane.steps[i].back;
        let turns = self.turns(step);
        let (turn, t) = if turns { (smooth((whole / TURN).min(1.0)), ((whole - TURN) / (1.0 - TURN)).max(0.0)) } else { (0.0, whole) };
        let turned = (if step > 0 && back(step - 1) { 1.0 } else { 0.0 } + turn) * std::f64::consts::PI;
        // the last step stands the crane up, then its wings come down to level (half way through
        // the step): one after the other, so the paper rests between them (`plan`)
        let last = step + 1 == steps;
        let stand = if last { stood(t) * std::f64::consts::FRAC_PI_2 } else { 0.0 };
        let eased = if last && t <= 0.5 { 0.5 * smooth(((t - STAND) / (0.5 - STAND)).clamp(0.0, 1.0)) } else { t * t * (3.0 - 2.0 * t) };
        // (the wings' beat moves the wings alone: the body stays as full as it is)
        let f = if last { (eased + self.flap).clamp(0.0, 1.0) } else { eased } * FRAMES as f64;
        let (i, w) = ((f.floor() as usize).min(FRAMES - 1), (f - f.floor().min((FRAMES - 1) as f64)) as f32);
        let frames = &self.baked[step];
        let mut x: Vec<[f32; 3]> = frames[i].iter().zip(&frames[i + 1]).map(|(a, b)| [a[0] + (b[0] - a[0]) * w, a[1] + (b[1] - a[1]) * w, a[2] + (b[2] - a[2]) * w]).collect();
        // the body fills out as the wings come level
        if last {
            let fill = (PUFF * smooth(((eased / 0.5 - 0.45) / 0.55).clamp(0.0, 1.0))) as f32;
            for (p, d) in x.iter_mut().zip(&self.puff) {
                p[2] += d * fill;
            }
        }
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
        let x = pose(&x);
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
        let centre = [a.0[0] + (b.0[0] - a.0[0]) * e, a.0[1] + (b.0[1] - a.0[1]) * e, a.0[2] + (b.0[2] - a.0[2]) * e];
        // (and never less than the paper reaches from there now: folding, it stands up off the
        // table, toward the camera, and would leave the frame)
        let now = x.iter().map(|p| ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2) + (p[2] - centre[2]).powi(2)).sqrt()).fold(0.0, f32::max);
        self.fit = (centre, (a.1 + (b.1 - a.1) * e).max(now));
        let near = |v: f64| smooth((v.min(1.0 - v) / 0.07).clamp(0.0, 1.0));
        let astir = if last || lift > 0.0 { 1.0 } else { near(t.clamp(0.0, 1.0)).max(near(turn)) };
        Posed { x, step, eased, t, up: [st, -ct * ss, ct * cs], astir }
    }

    /// The mesh at `at`, as vertex floats (three vertices per triangle).
    /// Returns the time on the states' clock (state `n` is reached at `n`).
    pub fn vertices(&mut self, at: f64, gap: f64, lift: f32, out: &mut Vec<f32>) -> f32 {
        let Posed { mut x, step, eased, t, astir, .. } = self.posed(at, lift);
        let (from, to) = (self.crane.steps[step].from, self.crane.steps[step].to);
        let m = &self.model;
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
        // (over every state, so a face's shade does not jump where one step hands over to the next)
        let (lo, hi) = m.level.iter().flatten().fold((0.0f64, 0.0f64), |(lo, hi), &l| (lo.min(l), hi.max(l)));
        let normal: Vec<[f32; 3]> = lift.iter().map(|&n| unit(n)).collect();
        let mut depth = vec![0.0f32; m.faces];
        for face in 0..m.faces {
            let level = m.level[from][face] + (m.level[to][face] - m.level[from][face]) * eased;
            depth[face] = ((hi - level) / (hi - lo).max(1.0)) as f32;
            // a face that turns over leaves one stack and lands in another: its offset passes through zero
            let side = |state: usize| if m.iso[state][face].flipped() { -1.0 } else { 1.0 } * m.level[state][face];
            let up = ((side(from) + (side(to) - side(from)) * eased) * gap) as f32;
            let n = normal[face];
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
        // The shade under the layers' edges, while the paper lies still: from each edge of a
        // face a narrow strip goes outward in the face's plane, just under it, dark at the edge
        // and clear at its far side. Under the face's own neighbours it is hidden (they lie
        // over it); past a folded or a cut edge it falls on the layers below, or on the table.
        // (marked for the shader by a crease distance of 200, its strength in the third)
        let mut rim = std::mem::take(&mut self.rim);
        rim.clear();
        let still = (1.0 - astir) as f32;
        if still > 0.004 {
            let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let (wide, under) = (RIM as f32, (gap * 0.5) as f32);
            // (where the edges of several layers lie on each other, in a stack, only the top
            // one shades: one shade, not as many as there are layers)
            let mut top: std::collections::HashMap<[i32; 4], (f32, u32, u8)> = std::collections::HashMap::new();
            for &(ti, k) in &self.edges {
                let tri = m.tris[ti as usize];
                let l = lift[m.tri_face[ti as usize] as usize];
                let (pa, pb) = (add(x[tri[k as usize] as usize], l), add(x[tri[(k as usize + 1) % 3] as usize], l));
                let grid = |v: f32| (v * 120.0).round() as i32;
                let (ka, kb) = ([grid(pa[0]), grid(pa[1])], [grid(pb[0]), grid(pb[1])]);
                let key = if ka <= kb { [ka[0], ka[1], kb[0], kb[1]] } else { [kb[0], kb[1], ka[0], ka[1]] };
                let z = pa[2] + pb[2];
                let slot = top.entry(key).or_insert((z, ti, k));
                if z > slot.0 {
                    *slot = (z, ti, k);
                }
            }
            let mut kept: Vec<(u32, u8)> = top.into_values().map(|(_, ti, k)| (ti, k)).collect();
            kept.sort_unstable();
            for &(ti, k) in &kept {
                let tri = m.tris[ti as usize];
                let l = lift[m.tri_face[ti as usize] as usize];
                let p = |i: usize| add(x[tri[i % 3] as usize], l);
                let (pa, pb, pc) = (p(k as usize), p(k as usize + 1), p(k as usize + 2));
                let along = unit(sub(pb, pa));
                let inward = sub(sub(pc, pa), [along[0] * dot(sub(pc, pa), along), along[1] * dot(sub(pc, pa), along), along[2] * dot(sub(pc, pa), along)]);
                let out = unit([-inward[0], -inward[1], -inward[2]]);
                let far = |q: [f32; 3]| [q[0] + out[0] * wide, q[1] + out[1] * wide, q[2] + out[2] * wide - under];
                let near = |q: [f32; 3]| [q[0], q[1], q[2] - under];
                for (q, shade) in [(near(pa), still), (near(pb), still), (far(pb), 0.0), (near(pa), still), (far(pb), 0.0), (far(pa), 0.0)] {
                    rim.extend_from_slice(&[q[0], q[1], q[2], 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 100.0, 200.0, shade, 100.0, 1e3, 1e3, 1e3, 1e3]);
                }
            }
        }
        self.rim = rim;
        // the crane's back: a strip of paper between the two halves of the body, where they
        // have parted (marked for the shader by a crease distance of 300: dyed on both sides)
        if step + 1 == self.crane.steps.len() {
            let back = ([[100.0, 300.0, 100.0, 100.0]; 3], [1e3; 4]);
            for pair in self.back.windows(2) {
                let ((f0, b0), (f1, b1)) = (pair[0], pair[1]);
                let (pf0, pb0, pf1, pb1) = (x[f0 as usize], x[b0 as usize], x[f1 as usize], x[b1 as usize]);
                let apart = sub(pf0, pb0);
                if apart[0] * apart[0] + apart[1] * apart[1] + apart[2] * apart[2] < 1e-8 {
                    continue;
                }
                let paper = |v: u32| m.paper[v as usize];
                emit([pf0, pf1, pb1], [paper(f0), paper(f1), paper(b1)], 0.0, back);
                emit([pf0, pb1, pb0], [paper(f0), paper(b1), paper(b0)], 0.0, back);
            }
        }
        // (the last step makes its crease, the wings', between standing up and half way: by
        // then it is made, and is not pencilled as a fold still to make while the crane flies)
        let made = if step + 1 == self.crane.steps.len() { ((t - STAND) / (0.5 - STAND)).clamp(0.0, 1.0) } else { t.min(1.0) };
        (from as f64 + made) as f32
    }
}

/// How far the crane has stood up, through the first part of the last step's `t`.
pub fn stood(t: f64) -> f64 {
    smooth((t / STAND).clamp(0.0, 1.0))
}
