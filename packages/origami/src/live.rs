//! The crane folded live on the simulated sheet (`paper`): who holds what in each step, the
//! hand that carries a fold over, and when a step is over.

use crate::crane::{crane, Crane, Shape};
use crate::mesh::{Model, V3};
use crate::paper::{Meter, Paper, Params};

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
        // where the creases are marked on the paper: each triangle knows the lines of those
        // that pass close by (a crease is a chain of edges, so no triangle straddles one, and a
        // distance from a line runs straight across a triangle)
        let segments: Vec<([f64; 2], [f64; 2])> = paper.bends.iter().filter(|b| b.made).map(|b| (paper.rest[b.h.p as usize], paper.rest[b.h.q as usize])).collect();
        self.marks = paper.tris.iter().map(|t| {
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
        }).collect();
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

    /// The sheet as triangles to draw, 18 floats a corner: where it is, its normal, where it is
    /// on the paper (then 0, 0), how far it is on the paper from four creases (`marks`), and
    /// four zeros (the creases are there from the start).
    pub fn vertices(&self, out: &mut Vec<f32>) {
        let paper = &self.paper;
        out.clear();
        for (t, far) in paper.tris.iter().zip(&self.marks) {
            let x = t.map(|v| paper.x[v as usize]);
            let r = t.map(|v| paper.rest[v as usize]);
            let (a, b) = ([x[1][0] - x[0][0], x[1][1] - x[0][1], x[1][2] - x[0][2]], [x[2][0] - x[0][0], x[2][1] - x[0][1], x[2][2] - x[0][2]]);
            let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-12);
            // (wound the other way: the sheet starts white side up, and the dyed side is the
            // one drawn as the front)
            for k in [0, 2, 1] {
                out.extend_from_slice(&[x[k][0] as f32, x[k][1] as f32, x[k][2] as f32, (-n[0] / l) as f32, (-n[1] / l) as f32, (-n[2] / l) as f32, r[k][0] as f32, r[k][1] as f32, 0.0, 0.0]);
                out.extend_from_slice(&far[k]);
                out.extend_from_slice(&[0.0; 4]);
            }
        }
    }
}
