//! Playing a baked fold: the paper's pose at any point of the sequence, with its thickness,
//! as triangles ready to draw. Shared by the demo surface and the native checks.

use crate::crane::{check, crane, Crane, Shape, BACK, FRAMES, FRONT, HEAD, NECK, SCALE, TAIL};
use crate::mesh::Model;

/// The share of a step a turn of the paper takes.
/// How far apart the two sides of the finished body stand at the top, model units.
const PUFF: f64 = 0.11;

pub const TURN: f64 = 0.3;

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
        let baked: Vec<Vec<Vec<[f32; 3]>>> = (0..crane.steps.len()).map(|_| (0..=FRAMES).map(|_| (0..model.paper.len()).map(|_| vertex()).collect()).collect()).collect();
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
        Scene { crane, model, baked, crease, born, fit: ([0.0; 3], 1.0), puff, pace }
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

    /// The paper's pose at `at`, without thickness: where each vertex of the model is, turned
    /// and stood as the step has it and resting on the table (or `lift` above it). Sets `fit`.
    pub fn posed(&mut self, at: f64, lift: f32) -> Posed {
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
        self.fit = ([a.0[0] + (b.0[0] - a.0[0]) * e, a.0[1] + (b.0[1] - a.0[1]) * e, a.0[2] + (b.0[2] - a.0[2]) * e], a.1 + (b.1 - a.1) * e);
        Posed { x, step, eased, t, up: [st, -ct * ss, ct * cs] }
    }

    /// The mesh at `at`, as vertex floats (three vertices per triangle).
    /// Returns the time on the states' clock (state `n` is reached at `n`).
    pub fn vertices(&mut self, at: f64, gap: f64, lift: f32, out: &mut Vec<f32>) -> f32 {
        let Posed { mut x, step, eased, t, .. } = self.posed(at, lift);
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
        // Thickness only shows where layers lie on each other: a face out in the air, offset from
        // its neighbours by its level, would open a step at each of its creases, which reads as
        // the paper being cut. So a face keeps its offset as far as another face lies flat on it.
        let mut centre = vec![[0.0f32; 3]; m.faces];
        let mut corners = vec![0.0f32; m.faces];
        for (ti, tri) in m.tris.iter().enumerate() {
            let f = m.tri_face[ti] as usize;
            for &v in tri {
                centre[f] = add(centre[f], x[v as usize]);
            }
            corners[f] += 3.0;
        }
        let normal: Vec<[f32; 3]> = lift.iter().map(|&n| unit(n)).collect();
        for f in 0..m.faces {
            centre[f] = [centre[f][0] / corners[f], centre[f][1] / corners[f], centre[f][2] / corners[f]];
        }
        // (faces' triangles, to test whether two of them cover each other)
        let mut tris_of: Vec<Vec<usize>> = vec![Vec::new(); m.faces];
        for (ti, &f) in m.tri_face.iter().enumerate() {
            tris_of[f as usize].push(ti);
        }
        let touch: Vec<f32> = (0..m.faces).map(|f| {
            let n = normal[f];
            // a basis in the face's plane
            let a = unit(if n[0].abs() < 0.9 { cross(n, [1.0, 0.0, 0.0]) } else { cross(n, [0.0, 1.0, 0.0]) });
            let b = cross(n, a);
            let flat2 = |p: [f32; 3]| [p[0] * a[0] + p[1] * a[1] + p[2] * a[2], p[0] * b[0] + p[1] * b[1] + p[2] * b[2]];
            let tri2 = |ti: usize| m.tris[ti].map(|v| flat2(x[v as usize]));
            let mine: Vec<[[f32; 2]; 3]> = tris_of[f].iter().map(|&ti| tri2(ti)).collect();
            let mut best = 0.0f32;
            for g in 0..m.faces {
                if g == f {
                    continue;
                }
                let along = (n[0] * normal[g][0] + n[1] * normal[g][1] + n[2] * normal[g][2]).abs();
                let d = sub(centre[g], centre[f]);
                let apart = (n[0] * d[0] + n[1] * d[1] + n[2] * d[2]).abs();
                let flat = ((along - 0.985) / 0.013).clamp(0.0, 1.0);
                let near = (1.0 - (apart - 0.01) / 0.03).clamp(0.0, 1.0);
                let w = flat * flat * (3.0 - 2.0 * flat) * near * near * (3.0 - 2.0 * near);
                if w <= best {
                    continue;
                }
                if tris_of[g].iter().any(|&tj| { let t = tri2(tj); mine.iter().any(|s| overlap(s, &t)) }) {
                    best = w;
                }
            }
            best
        }).collect();
        let mut depth = vec![0.0f32; m.faces];
        for face in 0..m.faces {
            let level = m.level[from][face] + (m.level[to][face] - m.level[from][face]) * eased;
            depth[face] = ((hi - level) / (hi - lo).max(1.0)) as f32;
            // a face that turns over leaves one stack and lands in another: its offset passes through zero
            let side = |state: usize| if m.iso[state][face].flipped() { -1.0 } else { 1.0 } * m.level[state][face];
            let up = ((side(from) + (side(to) - side(from)) * eased) * gap) as f32 * touch[face];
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
        (from as f64 + t.min(1.0)) as f32
    }
}

/// How far the crane has stood up, through the first part of the last step's `t`.
pub fn stood(t: f64) -> f64 {
    smooth((t / 0.5 / 0.55).clamp(0.0, 1.0))
}

/// Whether two triangles in a plane cover some of the same area (more than a sliver along a
/// shared edge): no edge of either separates them.
fn overlap(p: &[[f32; 2]; 3], q: &[[f32; 2]; 3]) -> bool {
    let size = |t: &[[f32; 2]; 3]| (0..3).map(|i| ((t[i][0] - t[(i + 1) % 3][0]).powi(2) + (t[i][1] - t[(i + 1) % 3][1]).powi(2)).sqrt()).fold(0.0f32, f32::max);
    let slack = 0.02 * size(p).min(size(q));
    for (s, t) in [(p, q), (q, p)] {
        for i in 0..3 {
            let (u, v) = (s[i], s[(i + 1) % 3]);
            let e = [v[0] - u[0], v[1] - u[1]];
            let l = (e[0] * e[0] + e[1] * e[1]).sqrt().max(1e-9);
            let nrm = [-e[1] / l, e[0] / l];
            let side = |w: [f32; 2]| (w[0] - u[0]) * nrm[0] + (w[1] - u[1]) * nrm[1];
            let own = side(s[(i + 2) % 3]).signum();
            if t.iter().all(|&w| side(w) * own <= slack) {
                return false;
            }
        }
    }
    true
}
