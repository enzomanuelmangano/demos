//! The crane folded live on the simulated sheet (`paper`): who holds what in each step, the
//! hand that carries a fold over, and when a step is over.

use crate::crane::{crane, Crane, Shape};
use crate::mesh::{Model, V3};
use crate::paper::{Meter, Paper, Params};
use crate::play::Scene;

/// Seconds a fold takes to make, and the least it is left to settle.
const FOLD: f64 = 1.6;
const SETTLE: f64 = 0.6;

/// A point the hand carries: its vertex, the foot of its circle on the hinge, the way out from
/// the hinge, its radius and the angle it starts at.
type Grab = (usize, V3, V3, f64, f64);

pub struct Live {
    pub crane: Crane,
    pub model: Model,
    pub paper: Paper,
    /// The step being folded, and seconds into it.
    pub step: usize,
    pub time: f64,
    /// Whether the sheet lies turned over.
    pub turned: bool,
    grabbed: Vec<Grab>,
    hand: bool,
    /// For each corner of each triangle, how far it is on the paper from the (up to four)
    /// creases made so far that pass nearest its triangle; 100 where there is none.
    marks: Vec<[[f32; 4]; 3]>,
}

impl Live {
    /// The sheet flat on the table, cut no coarser than `size`, about to make the first fold.
    pub fn new(size: f64, params: Params) -> Live {
        let crane = crane(Shape::default());
        let model = Model::build(&crane.sheet);
        let paper = Paper::new(&model, size, params);
        let mut live = Live { crane, model, paper, step: 0, time: 0.0, turned: false, grabbed: Vec::new(), hand: false, marks: Vec::new() };
        live.begin(0);
        live
    }

    /// Takes hold of the paper for step `step`: one hand on what stays, the other on what it
    /// will carry over (if the step has paper to carry).
    pub fn begin(&mut self, step: usize) {
        let (model, paper) = (&self.model, &mut self.paper);
        let s = &self.crane.steps[step];
        self.step = step;
        self.time = 0.0;
        if s.back != self.turned {
            paper.turn_over();
            self.turned = s.back;
        }
        // one hand holds the paper that is in the same place before and after (a vertex on a
        // crease belongs to it if any of its faces does)
        let stays: Vec<bool> = (0..model.faces).map(|f| model.iso[s.from][f].near(&model.iso[s.to][f])).collect();
        let mut on = vec![false; paper.x.len()];
        for (t, &f) in paper.tris.iter().zip(&paper.tri_face) {
            if stays[f as usize] {
                for &v in t {
                    on[v as usize] = true;
                }
            }
        }
        paper.crease(model, s.to);
        paper.hold(|v| on[v]);
        self.marks = marks(paper);
        // the other hand: the paper that turns over does so over a line; the hand takes the part
        // furthest from the line whose paper goes furthest (if it goes twice as far as any
        // other's: when nothing leads like that the creases do the work), and carries it over on
        // a half circle about the line
        let flip = if self.turned { -1.0 } else { 1.0 };
        let mut lines: Vec<([f64; 2], [f64; 2], f64)> = Vec::new();
        let mut line_of: Vec<Option<usize>> = vec![None; model.faces];
        for f in 0..model.faces {
            let (a, b) = (&model.iso[s.from][f], &model.iso[s.to][f]);
            if a.flipped() == b.flipped() {
                continue;
            }
            let d = |r: [f64; 2]| {
                let (p, q) = (a.apply(r), b.apply(r));
                (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)
            };
            let far = paper.tris.iter().zip(&paper.tri_face).filter(|(_, &g)| g as usize == f).flat_map(|(t, _)| t.iter().map(|&v| paper.rest[v as usize])).fold(None, |best: Option<[f64; 2]>, r| match best {
                Some(b) if d(b) >= d(r) => Some(b),
                _ => Some(r),
            });
            let Some(far) = far else { continue };
            let (p, q) = (a.apply(far), b.apply(far));
            let (mid, d) = ([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], [q[0] - p[0], q[1] - p[1]]);
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if l < 1e-6 {
                continue;
            }
            // (the same line, whichever way its normal was found to point)
            let n = [d[0] / l, d[1] / l];
            let n = if n[0] < -1e-9 || (n[0].abs() <= 1e-9 && n[1] < 0.0) { [-n[0], -n[1]] } else { n };
            let same = |m: &[f64; 2], k: &[f64; 2]| (k[0] - n[0]).abs() < 1e-6 && (k[1] - n[1]).abs() < 1e-6 && ((m[0] - mid[0]) * n[0] + (m[1] - mid[1]) * n[1]).abs() < 1e-6;
            let i = match lines.iter().position(|(m, k, _)| same(m, k)) {
                Some(i) => i,
                None => {
                    lines.push((mid, n, 0.0));
                    lines.len() - 1
                }
            };
            lines[i].2 = lines[i].2.max(l);
            line_of[f] = Some(i);
        }
        let lead = (0..lines.len()).max_by(|&a, &b| lines[a].2.total_cmp(&lines[b].2));
        self.hand = lead.is_some_and(|i| lines.iter().enumerate().all(|(j, l)| j == i || l.2 * 2.0 <= lines[i].2));
        self.grabbed.clear();
        if self.hand {
            let (mid, n) = (lines[lead.unwrap()].0, lines[lead.unwrap()].1);
            let (mid, n) = ([mid[0] * flip, mid[1]], [n[0] * flip, n[1]]);
            let away = |v: usize| (paper.x[v][0] - mid[0]) * n[0] + (paper.x[v][1] - mid[1]) * n[1];
            let mut all: Vec<usize> = paper.tris.iter().zip(&paper.tri_face).filter(|(_, &g)| line_of[g as usize] == lead).flat_map(|(t, _)| t.iter().map(|&v| v as usize)).collect();
            all.sort_unstable();
            all.dedup();
            let most = all.iter().map(|&v| away(v).abs()).fold(0.0, f64::max);
            // the line is the hinge: as high as the paper is there
            let at: Vec<f64> = all.iter().filter(|&&v| away(v).abs() < 0.05 * most).map(|&v| paper.x[v][2]).collect();
            let height = if at.is_empty() { paper.params.thickness / 2.0 } else { at.iter().sum::<f64>() / at.len() as f64 };
            for &v in all.iter().filter(|&&v| !on[v]) {
                let d = away(v);
                if d.abs() >= 0.8 * most {
                    let x = paper.x[v];
                    let up = x[2] - height;
                    self.grabbed.push((v, [x[0] - d * n[0], x[1] - d * n[1], height], [d.signum() * n[0], d.signum() * n[1], 0.0], (d * d + up * up).sqrt(), up.atan2(d.abs())));
                }
            }
        }
    }

    /// One frame of `dt` seconds of the step being folded. True once the fold is made and the
    /// paper has come to rest (or has been given three times as long to).
    pub fn tick(&mut self, dt: f64) -> bool {
        let step = &self.crane.steps[self.step];
        let s = (self.time / FOLD).min(1.0);
        let e = s * s * (3.0 - 2.0 * s);
        self.paper.aim(&self.model, step.from, step.to, e);
        if self.hand {
            // the creases follow the hand; once it has laid the paper down they press it flat
            self.paper.drive = if s < 1.0 { 0.1 } else { 1.0 };
            let thick = self.paper.params.thickness;
            let to: Vec<(usize, V3)> = if e < 0.94 {
                self.grabbed.iter().map(|&(v, foot, out, r, a0)| {
                    // it comes down on the other side a few sheets up: on the paper it lands on
                    let a1 = a0.max((4.0 * thick / r).min(1.0).asin());
                    let a = a0 + (std::f64::consts::PI - a1 - a0) * e;
                    (v, [foot[0] + out[0] * r * a.cos(), foot[1] + out[1] * r * a.cos(), foot[2] + r * a.sin()])
                }).collect()
            } else {
                Vec::new()
            };
            self.paper.carry(&to);
        }
        self.paper.step(dt);
        self.time += dt;
        let over = self.time >= FOLD + SETTLE && (Meter::read(&self.paper).speed <= 0.02 || self.time >= 3.0 * (FOLD + SETTLE));
        if over {
            self.paper.carry(&[]);
            self.paper.drive = 1.0;
        }
        over
    }

    /// What the meter reads against the state the step being folded ends in.
    pub fn read(&self) -> Meter {
        Meter::against(&self.paper, &self.model, self.crane.steps[self.step].to, self.turned)
    }

    /// The sheet as triangles to draw (`triangles`).
    pub fn vertices(&self, out: &mut Vec<f32>) {
        triangles(&self.paper, &self.marks, out);
    }
}

/// Where the creases are marked on the paper: for each corner of each triangle, how far it is
/// on the paper from the (up to four) creases made so far that pass nearest its triangle; 100
/// where there is none. Each triangle knows the lines of those that pass close by (a crease is
/// a chain of edges, so no triangle straddles one, and a distance from a line runs straight
/// across a triangle).
pub fn marks(paper: &Paper) -> Vec<[[f32; 4]; 3]> {
    let segments: Vec<([f64; 2], [f64; 2])> = paper.bends.iter().filter(|b| b.made).map(|b| (paper.rest[b.h.p as usize], paper.rest[b.h.q as usize])).collect();
    paper.tris.iter().map(|t| {
        let r = t.map(|v| paper.rest[v as usize]);
        let c = [(r[0][0] + r[1][0] + r[2][0]) / 3.0, (r[0][1] + r[1][1] + r[2][1]) / 3.0];
        // (the line's normal, its offset, how far the segment found on it is)
        let mut lines: Vec<([f64; 2], f64, f64)> = Vec::new();
        for (p, q) in &segments {
            let e = [q[0] - p[0], q[1] - p[1]];
            let l2 = e[0] * e[0] + e[1] * e[1];
            let u = (((c[0] - p[0]) * e[0] + (c[1] - p[1]) * e[1]) / l2).clamp(0.0, 1.0);
            let d = ((c[0] - p[0] - e[0] * u).powi(2) + (c[1] - p[1] - e[1] * u).powi(2)).sqrt();
            if d > 0.16 {
                continue;
            }
            let l = l2.sqrt();
            let n = [e[1] / l, -e[0] / l];
            let n = if n[0] < -1e-9 || (n[0].abs() <= 1e-9 && n[1] < 0.0) { [-n[0], -n[1]] } else { n };
            let o = n[0] * p[0] + n[1] * p[1];
            match lines.iter_mut().find(|(m, k, _)| (m[0] - n[0]).abs() < 1e-6 && (m[1] - n[1]).abs() < 1e-6 && (k - o).abs() < 1e-6) {
                Some(line) => line.2 = line.2.min(d),
                None => lines.push((n, o, d)),
            }
        }
        lines.sort_by(|a, b| a.2.total_cmp(&b.2));
        let mut far = [[1e2f32; 4]; 3];
        for (k, (n, o, _)) in lines.iter().take(4).enumerate() {
            for i in 0..3 {
                far[i][k] = (n[0] * r[i][0] + n[1] * r[i][1] - o).abs() as f32;
            }
        }
        far
    }).collect()
}

/// The sheet as triangles to draw, 18 floats a corner: where it is, its normal, where it is on
/// the paper (then 0, 0), how far it is on the paper from four creases (`marks`), and four
/// zeros (the creases are there from the start).
pub fn triangles(paper: &Paper, marks: &[[[f32; 4]; 3]], out: &mut Vec<f32>) {
    out.clear();
    for (t, far) in paper.tris.iter().zip(marks) {
        let x = t.map(|v| paper.x[v as usize]);
        let r = t.map(|v| paper.rest[v as usize]);
        let (a, b) = ([x[1][0] - x[0][0], x[1][1] - x[0][1], x[1][2] - x[0][2]], [x[2][0] - x[0][0], x[2][1] - x[0][1], x[2][2] - x[0][2]]);
        let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
        // (wound the other way: the sheet starts white side up, and the dyed side is the one
        // drawn as the front)
        for k in [0, 2, 1] {
            out.extend_from_slice(&[x[k][0] as f32, x[k][1] as f32, x[k][2] as f32, (-n[0] / l) as f32, (-n[1] / l) as f32, (-n[2] / l) as f32, r[k][0] as f32, r[k][1] as f32, 0.0, 0.0]);
            out.extend_from_slice(&far[k]);
            out.extend_from_slice(&[0.0; 4]);
        }
    }
}

/// The crane folded on the simulated sheet, led by the fold solved ahead (`play::Scene`): the
/// sheet goes where the solved faces go, and being one sheet with thickness that cannot pass
/// through itself, it stacks, bends and closes on its creases as paper does. Which side of a
/// layer a point belongs on is not guessed from where it happens to be: the exact flat states
/// say it, wherever the two lie on each other in the state the step starts from or ends in.
pub struct Led {
    pub scene: Scene,
    pub paper: Paper,
    /// For each vertex of the sheet: the triangle of the model it is in, and its weights on it.
    skin: Vec<(usize, [f64; 3])>,
    /// The faces each vertex is a corner of.
    faces_of: Vec<Vec<u32>>,
    tris: Vec<[u32; 3]>,
    tri_face: Vec<u32>,
    /// Where each vertex lies in the flat states the step starts from and ends in.
    flat: [Vec<[f64; 2]>; 2],
    step: Option<usize>,
    marks: Vec<[[f32; 4]; 3]>,
}

impl Led {
    pub fn new(bake: &[u8], size: f64, params: Params) -> Led {
        let scene = Scene::new(bake);
        let mut paper = Paper::new(&scene.model, size, Params { gravity: 0.0, ..params });
        paper.guide = 0.06;
        let m = &scene.model;
        let skin = paper.rest.iter().map(|&p| {
            let mut best = (0, [1.0, 0.0, 0.0], f64::MIN);
            for (ti, t) in m.tris.iter().enumerate() {
                let q = t.map(|v| m.paper[v as usize]);
                let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[1][1] - q[0][1]) * (q[2][0] - q[0][0]);
                let w = |a: [f64; 2], b: [f64; 2]| ((a[0] - p[0]) * (b[1] - p[1]) - (a[1] - p[1]) * (b[0] - p[0])) / area;
                let bary = [w(q[1], q[2]), w(q[2], q[0]), w(q[0], q[1])];
                let low = bary.iter().copied().fold(f64::MAX, f64::min);
                if low > best.2 {
                    best = (ti, bary, low);
                }
            }
            (best.0, best.1)
        }).collect();
        let mut faces_of: Vec<Vec<u32>> = vec![Vec::new(); paper.x.len()];
        for (t, &f) in paper.tris.iter().zip(&paper.tri_face) {
            for &v in t {
                if !faces_of[v as usize].contains(&f) {
                    faces_of[v as usize].push(f);
                }
            }
        }
        let (tris, tri_face) = (paper.tris.clone(), paper.tri_face.clone());
        let mut led = Led { scene, paper, skin, faces_of, tris, tri_face, flat: [Vec::new(), Vec::new()], step: None, marks: Vec::new() };
        led.lead(0.0);
        led.paper.x = led.paper.target.clone();
        led
    }

    /// Sets where the sheet is led at `at` (step and progress through it, as `Scene` counts).
    fn lead(&mut self, at: f64) -> (usize, f64) {
        let posed = self.scene.posed(at, 0.0);
        let (m, paper) = (&self.scene.model, &mut self.paper);
        let st = &self.scene.crane.steps[posed.step];
        let (from, to) = (st.from, st.to);
        if self.step != Some(posed.step) {
            self.step = Some(posed.step);
            paper.crease(m, to);
            self.marks = marks(paper);
            for (k, s) in [from, to].into_iter().enumerate() {
                self.flat[k] = (0..paper.x.len()).map(|v| m.iso[s][paper.vert_face[v] as usize].apply(paper.rest[v])).collect();
            }
        }
        // each face stands in the stack at its level, a thickness a level: up the stack's own
        // axis, so paper in flight is carried from its height in one stack to its height in
        // the other, and the hinge it turns on stays where it lies
        let x = &posed.x;
        let thick = paper.params.thickness;
        let up = posed.up.map(f64::from);
        let off: Vec<[f64; 3]> = (0..m.faces).map(|f| {
            let h = (m.level[from][f] + (m.level[to][f] - m.level[from][f]) * posed.eased) * thick;
            [up[0] * h, up[1] * h, up[2] * h]
        }).collect();
        for v in 0..paper.x.len() {
            let (ti, w) = self.skin[v];
            let t = m.tris[ti];
            let mut p = [0.0f64; 3];
            for k in 0..3 {
                for c in 0..3 {
                    p[c] += w[k] * f64::from(x[t[k] as usize][c]);
                }
            }
            let of = &self.faces_of[v];
            for &f in of {
                for c in 0..3 {
                    p[c] += off[f as usize][c] / of.len() as f64;
                }
            }
            paper.target[v] = p;
        }
        // (the stack rests on the table by its lowest sheet)
        let low = paper.target.iter().map(|p| p[2]).fold(f64::MAX, f64::min);
        for p in &mut paper.target {
            p[2] += thick / 2.0 - low;
        }
        (posed.step, posed.eased)
    }

    /// One frame of `dt` seconds with the fold at `at`.
    pub fn follow(&mut self, at: f64, dt: f64) {
        let (step, eased) = self.lead(at);
        let Led { scene, paper, faces_of, tris, tri_face, flat, .. } = self;
        let m = &scene.model;
        let st = &scene.crane.steps[step];
        let side = |k: usize, s: usize, v: usize, ti: usize| side(m, faces_of, tris, tri_face, &flat[k], s, v, ti);
        let rule = |v: usize, ti: usize| match (side(0, st.from, v, ti), side(1, st.to, v, ti)) {
            (Some(a), Some(b)) => Some(if eased < 0.5 { a } else { b }),
            (a, b) => a.or(b),
        };
        paper.step_ruled(dt, &rule);
    }

    /// What the meter reads; `off` is the furthest a point is from where it is led.
    pub fn read(&self) -> Meter {
        let mut m = Meter::read(&self.paper);
        m.off = self.paper.x.iter().zip(&self.paper.target).map(|(a, b)| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()).fold(0.0, f64::max);
        m
    }

    /// The sheet as triangles to draw (`triangles`).
    pub fn vertices(&self, out: &mut Vec<f32>) {
        triangles(&self.paper, &self.marks, out);
    }

    /// The points that are on the wrong side of a sheet, said in words (for looking into one).
    pub fn wrong(&self, state: usize, most: usize) -> Vec<String> {
        let (m, paper) = (&self.scene.model, &self.paper);
        let mut out = Vec::new();
        for &(v, ti, gap, side) in &paper.near {
            let q = paper.tris[ti as usize].map(|i| paper.x[i as usize]);
            let (c, bary) = crate::paper::closest(paper.x[v as usize], q);
            let x = paper.x[v as usize];
            let u = [x[0] - c[0], x[1] - c[1], x[2] - c[2]];
            let (a, b) = ([q[1][0] - q[0][0], q[1][1] - q[0][1], q[1][2] - q[0][2]], [q[2][0] - q[0][0], q[2][1] - q[0][1], q[2][2] - q[0][2]]);
            let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            let depth = (u[0] * n[0] + u[1] * n[1] + u[2] * n[2]) * side / l;
            if side != 0.0 && bary.iter().all(|&b| b > 1e-4) && depth < 0.0 && out.len() < most {
                let ft = paper.tri_face[ti as usize] as usize;
                let tz = paper.tris[ti as usize].map(|i| paper.target[i as usize][2]);
                let st = &self.scene.crane.steps[self.step.unwrap_or(0)];
                let (sa, sb) = (self::side(m, &self.faces_of, &self.tris, &self.tri_face, &self.flat[0], st.from, v as usize, ti as usize), self::side(m, &self.faces_of, &self.tris, &self.tri_face, &self.flat[1], st.to, v as usize, ti as usize));
                let moves = |f: usize| !m.iso[st.from][f].near(&m.iso[st.to][f]);
                let head = format!("from {sa:?} to {sb:?} v moves {:?} tri moves {} flat {:.3?} in {:.3?} | ", self.faces_of[v as usize].iter().map(|&f| moves(f as usize)).collect::<Vec<_>>(), moves(ft), self.flat[0][v as usize], self.tris[ti as usize].map(|i| self.flat[0][i as usize]));
                out.push(head + &format!("v{v} rest {:.3?} x {:.3?} target z {:.4} faces {:?} ranks {:?} | tri {ti} face {ft} rank {} flipped {} z {:.4?} target z {:.4?} n.z {:.2} | side {side} depth {depth:.4} gap {gap:.4}", paper.rest[v as usize], x, paper.target[v as usize][2], self.faces_of[v as usize], self.faces_of[v as usize].iter().map(|&f| m.rank[state][f as usize]).collect::<Vec<_>>(), m.rank[state][ft], m.iso[state][ft].flipped(), [q[0][2], q[1][2], q[2][2]], tz, n[2] / l));
            }
        }
        out
    }
}

/// The side of triangle `ti` vertex `v` belongs on in a flat state (`flat`: where each vertex
/// lies in it), if the vertex lies on the triangle there: 1 the side the triangle's normal
/// points to, -1 the other, 0 beside it (not all its faces are on one side of the triangle's).
#[allow(clippy::too_many_arguments)]
fn side(m: &Model, faces_of: &[Vec<u32>], tris: &[[u32; 3]], tri_face: &[u32], flat: &[[f64; 2]], s: usize, v: usize, ti: usize) -> Option<f64> {
    let ft = tri_face[ti] as usize;
    let (p, q) = (flat[v], tris[ti].map(|i| flat[i as usize]));
    let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[1][1] - q[0][1]) * (q[2][0] - q[0][0]);
    if area.abs() < 1e-12 {
        return None;
    }
    let w = |a: [f64; 2], b: [f64; 2]| ((a[0] - p[0]) * (b[1] - p[1]) - (a[1] - p[1]) * (b[0] - p[0])) / area;
    // (on its edge or its corner counts: there the sheets still lie one on the other)
    if w(q[1], q[2]) < -1e-6 || w(q[2], q[0]) < -1e-6 || w(q[0], q[1]) < -1e-6 {
        return None;
    }
    let (mut over, mut under) = (false, false);
    for &f in &faces_of[v] {
        over |= m.rank[s][f as usize] > m.rank[s][ft];
        under |= m.rank[s][f as usize] < m.rank[s][ft];
        // (in the same layer as the triangle it is beside it, not on it)
        if f as usize == ft || m.rank[s][f as usize] == m.rank[s][ft] {
            return Some(0.0);
        }
    }
    // (a fold that wraps the triangle's layer is beside it too: its back is past the edge)
    if over == under {
        return Some(0.0);
    }
    Some(if over { 1.0 } else { -1.0 } * if m.iso[s][ft].flipped() { -1.0 } else { 1.0 })
}
