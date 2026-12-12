//! Paper as one simulated thing: a sheet with thickness that keeps its lengths, resists bending
//! except along its creases, and cannot pass through the table or through itself. What is drawn
//! is what is simulated; there are no layer numbers, offsets or spines added afterwards.
//!
//! The exact flat states (`flat`, `mesh::Model`) are not drawn any more: they say where each
//! crease is aiming (its fold angle in the state a step ends in), and they are the referee a
//! simulated step is measured against (`Meter`).
//!
//! Solved with XPBD in small steps: predict, then one pass over the constraints, many times a
//! frame. Units: the sheet's own (the crane's square is 2 sqrt 2 on a side), seconds, and a
//! sheet that weighs 1.

use crate::flat::V2;
use crate::mesh::{Hinge, Model, V3};
use crate::sim::dihedral;
use std::collections::HashMap;

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn len(a: V3) -> f64 {
    dot(a, a).sqrt()
}

#[derive(Clone, Copy, Debug)]
pub struct Params {
    /// Small steps a call to `step` is cut into.
    pub substeps: usize,
    /// How thick the paper is: the distance kept between the middles of two sheets lying on
    /// each other, and twice the height of a sheet's middle above the table.
    pub thickness: f64,
    pub gravity: f64,
    /// Bending stiffness of the paper away from creases, and of a crease toward its aim.
    pub stiff: f64,
    pub crease: f64,
    /// How much of its speed the paper loses a second (air, and the paper's own damping).
    pub damping: f64,
    /// How much of its sliding a point on the table loses in a small step.
    pub friction: f64,
    /// How closed a crease may aim, short of pi: sheets have thickness, a fold is never flat.
    pub closed: f64,
    /// Stiffness of a hand's hold on a point.
    pub grip: f64,
    /// How hard a hand presses down on what it holds, in weights of the paper under it.
    pub press: f64,
    /// How much of the way a face of the crease pattern is pulled back to flat and rigid in a
    /// small step: 0 is paper that bends anywhere, 1 is card that only folds on its creases.
    pub flat: f64,
    /// How much of its sliding paper loses on paper in a small step.
    pub rub: f64,
    /// How far ahead contacts are looked for, once a frame: no point may move further in one.
    pub reach: f64,
}

impl Default for Params {
    fn default() -> Self {
        Params { substeps: 24, thickness: 0.006, gravity: 12.0, stiff: 0.4, crease: 8.0, damping: 6.0, friction: 0.5, closed: 0.02, grip: 4000.0, press: 4.0, flat: 0.03, rub: 0.3, reach: 0.05 }
    }
}

/// Two triangles on an edge: paper that bends there, or a crease that folds.
#[derive(Clone, Copy, Debug)]
pub struct Bend {
    /// The fine edge and its two triangles (`fa`, `fb` are the crease pattern's faces).
    pub h: Hinge,
    /// The fold angle it aims at (0 where the paper is not creased).
    pub aim: f64,
    /// Torsional stiffness, energy per radian squared.
    pub k: f64,
    /// Whether it is a crease that has been made (before that it is paper like any other).
    pub made: bool,
}

pub struct Paper {
    pub params: Params,
    /// Where each vertex is on the flat sheet.
    pub rest: Vec<V2>,
    pub x: Vec<V3>,
    pub v: Vec<V3>,
    /// Inverse mass.
    pub w: Vec<f64>,
    pub tris: Vec<[u32; 3]>,
    /// The crease pattern's face each triangle is part of, and one for each vertex.
    pub tri_face: Vec<u32>,
    pub vert_face: Vec<u32>,
    pub edges: Vec<(u32, u32, f64)>,
    pub bends: Vec<Bend>,
    /// Where a hand holds each vertex, if one does.
    pub held: Vec<Option<V3>>,
    /// Where a hand carries each vertex to, if one does: the hand that makes the fold.
    pub carried: Vec<Option<V3>>,
    /// How much of their stiffness the creases put into reaching their aim: 1 when the creases
    /// lead the fold, less while a hand leads and they only follow.
    pub drive: f64,
    /// Where each vertex is led, and how much of the way there it goes in a small step (0: it
    /// is not led; then hands and creases move the paper). Led paper is not pulled flat or
    /// folded by its creases: what leads it is already flat faces folding on their creases.
    pub target: Vec<V3>,
    pub guide: f64,
    /// The vertices of each flat piece (the faces between the creases made so far), and its
    /// middle on the sheet (by mass).
    pub faces: Vec<Vec<u32>>,
    centre: Vec<V2>,
    /// Paper near paper: a vertex, a triangle, the distance to keep, and the side of the
    /// triangle the vertex is on (0 while it is beside it, not over it; 2 or -2 when a rule
    /// told the side).
    pub near: Vec<(u32, u32, f64, f64)>,
    side: HashMap<(u32, u32), f64>,
    prev: Vec<V3>,
}

impl Paper {
    /// The model's sheet, cut finer (no edge longer than `size`) so it can bend, lying flat on
    /// the table in the model's first state.
    pub fn new(model: &Model, size: f64, params: Params) -> Paper {
        let (mut rest, mut tris, mut tri_face) = (model.paper.clone(), model.tris.clone(), model.tri_face.clone());
        // split the longest edge until none is too long: every crease stays a chain of edges
        loop {
            let mut longest = (size, 0u32, 0u32);
            for t in &tris {
                for k in 0..3 {
                    let (p, q) = (t[k], t[(k + 1) % 3]);
                    let (a, b) = (rest[p as usize], rest[q as usize]);
                    let l = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
                    if l > longest.0 + 1e-9 {
                        longest = (l, p.min(q), p.max(q));
                    }
                }
            }
            if longest.0 <= size {
                break;
            }
            let (_, p, q) = longest;
            let (a, b) = (rest[p as usize], rest[q as usize]);
            rest.push([(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
            let m = (rest.len() - 1) as u32;
            let (mut out, mut faces) = (Vec::with_capacity(tris.len() + 2), Vec::with_capacity(tris.len() + 2));
            for (t, &f) in tris.iter().zip(&tri_face) {
                match (0..3).find(|&k| (t[k].min(t[(k + 1) % 3]), t[k].max(t[(k + 1) % 3])) == (p, q)) {
                    Some(k) => {
                        let (i, j, o) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                        out.push([i, m, o]);
                        out.push([m, j, o]);
                        faces.push(f);
                        faces.push(f);
                    }
                    None => {
                        out.push(*t);
                        faces.push(f);
                    }
                }
            }
            tris = out;
            tri_face = faces;
        }
        let n = rest.len();
        let mut vert_face = vec![0u32; n];
        let mut mass = vec![0.0f64; n];
        let area = |t: &[u32; 3]| {
            let (a, b, c) = (rest[t[0] as usize], rest[t[1] as usize], rest[t[2] as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
        };
        let total: f64 = tris.iter().map(area).sum();
        for (t, &f) in tris.iter().zip(&tri_face) {
            for &v in t {
                vert_face[v as usize] = f;
                mass[v as usize] += area(t) / 3.0 / total;
            }
        }
        let mut by_edge: HashMap<(u32, u32), Vec<(u32, u32)>> = HashMap::new();
        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (p, q, o) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                by_edge.entry((p.min(q), p.max(q))).or_default().push((ti as u32, o));
            }
        }
        let mut keys: Vec<_> = by_edge.keys().copied().collect();
        keys.sort_unstable();
        let (mut edges, mut bends) = (Vec::new(), Vec::new());
        for key in keys {
            let around = &by_edge[&key];
            let (a, b) = (rest[key.0 as usize], rest[key.1 as usize]);
            let l = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
            edges.push((key.0, key.1, l));
            if around.len() == 2 {
                let ((ta, a), (tb, b)) = (around[0], around[1]);
                let t = tris[ta as usize];
                let k = (0..3).find(|&k| t[k] == a).unwrap();
                let (p, q) = (t[(k + 1) % 3], t[(k + 2) % 3]);
                let h = Hinge { p, q, a, b, fa: tri_face[ta as usize], fb: tri_face[tb as usize], rest: l };
                // a crease folds like a piano hinge, stiffness by its length; paper bends like a
                // plate, stiffer the shorter the triangles on the edge are
                let k = if h.fa != h.fb { params.crease * l } else { params.stiff * l * l / (area(&tris[ta as usize]) + area(&tris[tb as usize])) };
                bends.push(Bend { h, aim: 0.0, k, made: false });
            }
        }
        let half = params.thickness / 2.0;
        let x: Vec<V3> = rest.iter().zip(&vert_face).map(|(p, &f)| {
            let q = model.iso[0][f as usize].apply(*p);
            [q[0], q[1], half]
        }).collect();
        let mut faces: Vec<Vec<u32>> = vec![Vec::new(); model.faces];
        for (t, &f) in tris.iter().zip(&tri_face) {
            for &v in t {
                if !faces[f as usize].contains(&v) {
                    faces[f as usize].push(v);
                }
            }
        }
        let centre = faces.iter().map(|f| {
            let m: f64 = f.iter().map(|&v| mass[v as usize]).sum();
            let c = f.iter().fold([0.0, 0.0], |c, &v| [c[0] + rest[v as usize][0] * mass[v as usize], c[1] + rest[v as usize][1] * mass[v as usize]]);
            [c[0] / m, c[1] / m]
        }).collect();
        Paper { params, prev: x.clone(), v: vec![[0.0; 3]; n], w: mass.iter().map(|m| 1.0 / m).collect(), held: vec![None; n], carried: vec![None; n], drive: 1.0, target: x.clone(), guide: 0.0, faces, centre, near: Vec::new(), side: HashMap::new(), rest, x, tris, tri_face, vert_face, edges, bends }
    }

    /// Makes the creases a step needs: a crease of the pattern is only paper until the first
    /// state it is folded in (here, any up to `state`), stiff as the paper around it and part of
    /// the same flat piece. Once made it is a hinge for good.
    pub fn crease(&mut self, model: &Model, state: usize) {
        let mut piece: Vec<usize> = (0..model.faces).collect();
        fn root(piece: &mut [usize], mut f: usize) -> usize {
            while piece[f] != f {
                piece[f] = piece[piece[f]];
                f = piece[f];
            }
            f
        }
        let area = |t: &[u32; 3]| {
            let (a, b, c) = (self.rest[t[0] as usize], self.rest[t[1] as usize], self.rest[t[2] as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
        };
        let mut around: HashMap<(u32, u32), f64> = HashMap::new();
        for t in &self.tris {
            for k in 0..3 {
                let (i, j) = (t[k], t[(k + 1) % 3]);
                *around.entry((i.min(j), i.max(j))).or_default() += area(t);
            }
        }
        for b in &mut self.bends {
            let made = b.h.fa != b.h.fb && (0..=state).any(|s| model.angle(s, &b.h) != 0.0);
            b.made = made;
            b.k = if made { self.params.crease * b.h.rest } else { self.params.stiff * b.h.rest * b.h.rest / around[&(b.h.p.min(b.h.q), b.h.p.max(b.h.q))] };
            if !made {
                b.aim = 0.0;
                let (ra, rb) = (root(&mut piece, b.h.fa as usize), root(&mut piece, b.h.fb as usize));
                piece[ra] = rb;
            }
        }
        let mut index: HashMap<usize, usize> = HashMap::new();
        self.faces.clear();
        for (t, &f) in self.tris.iter().zip(&self.tri_face) {
            let r = root(&mut piece, f as usize);
            let next = index.len();
            let i = *index.entry(r).or_insert(next);
            if i == self.faces.len() {
                self.faces.push(Vec::new());
            }
            for &v in t {
                if !self.faces[i].contains(&v) {
                    self.faces[i].push(v);
                }
            }
        }
        self.centre = self.faces.iter().map(|f| {
            let m: f64 = f.iter().map(|&v| 1.0 / self.w[v as usize]).sum();
            let c = f.iter().fold([0.0, 0.0], |c, &v| [c[0] + self.rest[v as usize][0] / self.w[v as usize], c[1] + self.rest[v as usize][1] / self.w[v as usize]]);
            [c[0] / m, c[1] / m]
        }).collect();
    }

    /// Aims every crease that is made between the fold angles it has in two of the model's
    /// states, `s` of the way from the first to the second.
    pub fn aim(&mut self, model: &Model, from: usize, to: usize, s: f64) {
        let limit = std::f64::consts::PI - self.params.closed;
        for b in &mut self.bends {
            if b.made {
                let (a0, a1) = (model.angle(from, &b.h), model.angle(to, &b.h));
                b.aim = (a0 + (a1 - a0) * s).clamp(-limit, limit);
            }
        }
    }

    /// A hand takes hold of the vertices `which` picks, where they are.
    pub fn hold(&mut self, which: impl Fn(usize) -> bool) {
        for i in 0..self.x.len() {
            self.held[i] = which(i).then_some(self.x[i]);
        }
    }

    /// The hand that makes the fold carries these vertices to these places (and lets go of
    /// every other it carried).
    pub fn carry(&mut self, to: &[(usize, V3)]) {
        self.carried.iter_mut().for_each(|c| *c = None);
        for &(v, at) in to {
            self.carried[v] = Some(at);
        }
    }

    /// One frame of `dt` seconds.
    pub fn step(&mut self, dt: f64) {
        self.step_ruled(dt, &|_, _| None);
    }

    /// One frame of `dt` seconds, with a rule that says which side of a triangle a vertex
    /// belongs on where it knows (1: the side its normal points to, -1 the other); where it
    /// does not, the side is the one the vertex was first seen on.
    pub fn step_ruled(&mut self, dt: f64, rule: &dyn Fn(usize, usize) -> Option<f64>) {
        let p = self.params;
        let h = dt / p.substeps as f64;
        let floor = p.thickness / 2.0;
        self.find_near(rule);
        let led = self.guide > 0.0;
        for _ in 0..p.substeps {
            for i in 0..self.x.len() {
                self.prev[i] = self.x[i];
                self.v[i][2] -= p.gravity * h;
                self.x[i] = add(self.x[i], mul(self.v[i], h));
            }
            if led {
                for i in 0..self.x.len() {
                    self.x[i] = add(self.x[i], mul(sub(self.target[i], self.x[i]), self.guide));
                }
            }
            // a hand flat on the paper: it keeps what it holds from sliding, and presses it down
            // on whatever is under it (it does not hold it up in the air)
            for i in 0..self.x.len() {
                if let Some(at) = self.held[i] {
                    let s = self.w[i] / (self.w[i] + 1.0 / (p.grip * h * h));
                    self.x[i][0] += (at[0] - self.x[i][0]) * s;
                    self.x[i][1] += (at[1] - self.x[i][1]) * s;
                    self.x[i][2] -= p.press * p.gravity * h * h;
                }
            }
            for i in 0..self.x.len() {
                if let Some(at) = self.carried[i] {
                    let s = self.w[i] / (self.w[i] + 1.0 / (p.grip * h * h));
                    self.x[i] = add(self.x[i], mul(sub(at, self.x[i]), s));
                }
            }
            // the paper bends, and folds on its creases
            for b in self.bends.iter().filter(|_| !led) {
                let (theta, g) = dihedral(&self.x, &b.h);
                let ids = [b.h.a as usize, b.h.b as usize, b.h.p as usize, b.h.q as usize];
                let mut c = theta - b.aim;
                if c > std::f64::consts::PI {
                    c -= std::f64::consts::TAU;
                } else if c < -std::f64::consts::PI {
                    c += std::f64::consts::TAU;
                }
                let k = if b.made { b.k * self.drive } else { b.k };
                let denom: f64 = (0..4).map(|k| self.w[ids[k]] * dot(g[k], g[k])).sum::<f64>() + 1.0 / (k * h * h);
                if denom < 1e-12 {
                    continue;
                }
                let dl = -c / denom;
                for k in 0..4 {
                    self.x[ids[k]] = add(self.x[ids[k]], mul(g[k], dl * self.w[ids[k]]));
                }
            }
            // its faces are flat, unless something bends them
            if p.flat > 0.0 && !led {
                for (f, c) in self.faces.iter().zip(&self.centre) {
                    let (mut m, mut cx) = (0.0, [0.0; 3]);
                    for &v in f {
                        let mv = 1.0 / self.w[v as usize];
                        m += mv;
                        cx = add(cx, mul(self.x[v as usize], mv));
                    }
                    let cx = mul(cx, 1.0 / m);
                    // A (3x2) = sum m (x - cx)(r - c)^T; the nearest rigid placing is A (A^T A)^-1/2
                    let mut a = [[0.0f64; 2]; 3];
                    for &v in f {
                        let (mv, r) = (1.0 / self.w[v as usize], [self.rest[v as usize][0] - c[0], self.rest[v as usize][1] - c[1]]);
                        for k in 0..3 {
                            a[k][0] += mv * (self.x[v as usize][k] - cx[k]) * r[0];
                            a[k][1] += mv * (self.x[v as usize][k] - cx[k]) * r[1];
                        }
                    }
                    let m00 = a[0][0] * a[0][0] + a[1][0] * a[1][0] + a[2][0] * a[2][0];
                    let m01 = a[0][0] * a[0][1] + a[1][0] * a[1][1] + a[2][0] * a[2][1];
                    let m11 = a[0][1] * a[0][1] + a[1][1] * a[1][1] + a[2][1] * a[2][1];
                    let det = m00 * m11 - m01 * m01;
                    if det <= 1e-18 * (m00 + m11).powi(2) {
                        continue;
                    }
                    let sd = det.sqrt();
                    let tt = (m00 + m11 + 2.0 * sd).sqrt();
                    let (s00, s01, s11) = ((m00 + sd) / tt, m01 / tt, (m11 + sd) / tt);
                    let sdet = s00 * s11 - s01 * s01;
                    let (i00, i01, i11) = (s11 / sdet, -s01 / sdet, s00 / sdet);
                    for &v in f {
                        let r = [self.rest[v as usize][0] - c[0], self.rest[v as usize][1] - c[1]];
                        let (r0, r1) = (r[0] * i00 + r[1] * i01, r[0] * i01 + r[1] * i11);
                        let goal = [cx[0] + a[0][0] * r0 + a[0][1] * r1, cx[1] + a[1][0] * r0 + a[1][1] * r1, cx[2] + a[2][0] * r0 + a[2][1] * r1];
                        self.x[v as usize] = add(self.x[v as usize], mul(sub(goal, self.x[v as usize]), p.flat));
                    }
                }
            }
            // it does not stretch
            for _ in 0..2 {
                for &(i, j, l0) in &self.edges {
                    let (i, j) = (i as usize, j as usize);
                    let d = sub(self.x[i], self.x[j]);
                    let l = len(d);
                    let ws = self.w[i] + self.w[j];
                    if l < 1e-12 || ws <= 0.0 {
                        continue;
                    }
                    let s = (l - l0) / l / ws;
                    self.x[i] = add(self.x[i], mul(d, -s * self.w[i]));
                    self.x[j] = add(self.x[j], mul(d, s * self.w[j]));
                }
            }
            // it does not pass through itself
            for k in 0..self.near.len() {
                let (v, ti, gap, side) = self.near[k];
                let (told, side) = (side.abs() > 1.5, side.clamp(-1.0, 1.0));
                let (v, t) = (v as usize, self.tris[ti as usize].map(|i| i as usize));
                let (c, bary) = closest(self.x[v], [self.x[t[0]], self.x[t[1]], self.x[t[2]]]);
                let u = sub(self.x[v], c);
                let n = cross(sub(self.x[t[1]], self.x[t[0]]), sub(self.x[t[2]], self.x[t[0]]));
                let n = mul(n, side / len(n).max(1e-12));
                let d = len(u);
                // on the side it came from: kept `gap` away; through to the other: brought back
                // (beside it, past one of its edges, there is no side to be on: only a distance)
                // (right at its edge or corner it is still over it: sheets folded on the same
                // line have their points one exactly above the other)
                let beside = len(sub(u, mul(n, dot(u, n))));
                let over = bary.iter().all(|&b| b > 1e-4) || (told && beside < 0.5 * gap);
                let (dir, dist) = if over && side != 0.0 && dot(u, n) < 0.0 { (n, dot(u, n)) } else if d > 1e-9 { (mul(u, 1.0 / d), d) } else if side != 0.0 { (n, 0.0) } else { continue };
                if dist >= gap {
                    continue;
                }
                let wt = bary[0] * bary[0] * self.w[t[0]] + bary[1] * bary[1] * self.w[t[1]] + bary[2] * bary[2] * self.w[t[2]];
                let ws = self.w[v] + wt;
                if ws <= 0.0 {
                    continue;
                }
                // (brought back a part of a sheet's thickness at a time, not thrown)
                let push = (gap - dist).min(0.25 * p.thickness) / ws;
                // and paper rubs on paper: some of the sliding since the step began is taken back
                let slid = sub(sub(self.x[v], self.prev[v]), add(add(mul(sub(self.x[t[0]], self.prev[t[0]]), bary[0]), mul(sub(self.x[t[1]], self.prev[t[1]]), bary[1])), mul(sub(self.x[t[2]], self.prev[t[2]]), bary[2])));
                let slid = sub(slid, mul(dir, dot(slid, dir)));
                let mv = add(mul(dir, push), mul(slid, -p.rub / ws));
                self.x[v] = add(self.x[v], mul(mv, self.w[v]));
                for k in 0..3 {
                    self.x[t[k]] = add(self.x[t[k]], mul(mv, -bary[k] * self.w[t[k]]));
                }
            }
            // the table
            for i in 0..self.x.len() {
                if self.x[i][2] < floor {
                    self.x[i][2] = floor;
                    for k in 0..2 {
                        self.x[i][k] -= (self.x[i][k] - self.prev[i][k]) * p.friction;
                    }
                }
            }
            let keep = (1.0 - p.damping * h).max(0.0);
            for i in 0..self.x.len() {
                self.v[i] = mul(sub(self.x[i], self.prev[i]), keep / h);
            }
        }
    }

    /// Finds the paper that is near other paper (within `reach` of touching), and which side of
    /// it each point is on: remembered from when it first came near, so a point cannot end up on
    /// the far side of a sheet without having been seen to go round it.
    fn find_near(&mut self, rule: &dyn Fn(usize, usize) -> Option<f64>) {
        let p = self.params;
        let range = p.thickness + p.reach;
        let cell = (range * 2.0).max(1e-3);
        let key = |q: V3| [(q[0] / cell).floor() as i32, (q[1] / cell).floor() as i32, (q[2] / cell).floor() as i32];
        let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        assert!(self.x.iter().flatten().all(|c| c.is_finite() && c.abs() < 1e3), "the sheet flew apart");
        for (ti, t) in self.tris.iter().enumerate() {
            let q = t.map(|i| self.x[i as usize]);
            let lo = key([q[0][0].min(q[1][0]).min(q[2][0]) - range, q[0][1].min(q[1][1]).min(q[2][1]) - range, q[0][2].min(q[1][2]).min(q[2][2]) - range]);
            let hi = key([q[0][0].max(q[1][0]).max(q[2][0]) + range, q[0][1].max(q[1][1]).max(q[2][1]) + range, q[0][2].max(q[1][2]).max(q[2][2]) + range]);
            for i in lo[0]..=hi[0] {
                for j in lo[1]..=hi[1] {
                    for k in lo[2]..=hi[2] {
                        grid.entry([i, j, k]).or_default().push(ti as u32);
                    }
                }
            }
        }
        let mut side: HashMap<(u32, u32), f64> = HashMap::new();
        self.near.clear();
        for v in 0..self.x.len() {
            let Some(found) = grid.get(&key(self.x[v])) else { continue };
            for &ti in found {
                let t = self.tris[ti as usize].map(|i| i as usize);
                if t.contains(&v) {
                    continue;
                }
                let q = [self.x[t[0]], self.x[t[1]], self.x[t[2]]];
                let (c, bary) = closest(self.x[v], q);
                let u = sub(self.x[v], c);
                let d = len(u);
                if d > range {
                    continue;
                }
                // paper next to itself on the sheet is as close as the sheet makes it: a fold
                // brings the two sides of a crease together right up to the crease
                let r = |i: usize| [self.rest[i][0], self.rest[i][1], 0.0];
                let apart = len(sub(r(v), closest(r(v), [r(t[0]), r(t[1]), r(t[2])]).0));
                let gap = p.thickness.min(0.25 * apart);
                // (and paper lying straight between the two cannot be about to touch itself)
                if gap < 1e-6 || d > gap + p.reach || d > 0.6 * apart {
                    continue;
                }
                let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
                let over = dot(u, n) / (len(n) * d).max(1e-12);
                let inside = bary.iter().all(|&b| b > 1e-6);
                let s = match (rule(v, ti as usize), self.side.get(&(v as u32, ti))) {
                    // (twice as sure: it is told, not seen)
                    (Some(s), _) => 2.0 * s,
                    (None, Some(&s)) if s != 0.0 => s.clamp(-1.0, 1.0),
                    _ if inside || over.abs() > 0.5 => over.signum(),
                    _ => 0.0,
                };
                side.insert((v as u32, ti), s);
                self.near.push((v as u32, ti, gap, s));
            }
        }
        self.side = side;
    }

    /// The whole sheet turned over on the table (about the y axis), as a hand would.
    pub fn turn_over(&mut self) {
        let top = self.x.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
        let floor = self.params.thickness / 2.0;
        for p in self.x.iter_mut().chain(self.prev.iter_mut()) {
            *p = [-p[0], p[1], top - p[2] + floor];
        }
        for v in &mut self.v {
            *v = [0.0; 3];
        }
        for at in self.held.iter_mut().chain(self.carried.iter_mut()).flatten() {
            *at = [-at[0], at[1], top - at[2] + floor];
        }
    }
}

/// The point of a triangle closest to `p`, and its weights on the three corners.
pub fn closest(p: V3, t: [V3; 3]) -> (V3, [f64; 3]) {
    let (ab, ac, ap) = (sub(t[1], t[0]), sub(t[2], t[0]), sub(p, t[0]));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (t[0], [1.0, 0.0, 0.0]);
    }
    let bp = sub(p, t[1]);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (t[1], [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(t[0], mul(ab, v)), [1.0 - v, v, 0.0]);
    }
    let cp = sub(p, t[2]);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (t[2], [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(t[0], mul(ac, w)), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(t[1], mul(sub(t[2], t[1]), w)), [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (add(add(t[0], mul(ab, v)), mul(ac, w)), [1.0 - v - w, v, w])
}

/// How true a pose is, in numbers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Meter {
    /// The worst relative change of an edge's length, and the root mean square of them all.
    pub stretch: f64,
    pub stretch_rms: f64,
    /// How far the lowest point is under where the table lets it be.
    pub sunk: f64,
    /// The highest point, in sheets of thickness.
    pub height: f64,
    /// The fastest point.
    pub speed: f64,
    /// Against a flat state of the model: the worst distance of a vertex, in the plane, from
    /// where the state puts it; and how many of the sampled pairs of layers are in the wrong order.
    pub off: f64,
    pub misordered: usize,
    pub pairs: usize,
    /// Paper through paper: how many points are on the wrong side of a sheet they are near, and
    /// how many are closer to one than the thickness allows (by more than a tenth of it).
    pub through: usize,
    pub pressed: usize,
    pub contacts: usize,
}

impl Meter {
    pub fn read(paper: &Paper) -> Meter {
        let mut m = Meter::default();
        let mut sum = 0.0;
        for &(i, j, l0) in &paper.edges {
            let s = (len(sub(paper.x[i as usize], paper.x[j as usize])) - l0) / l0;
            m.stretch = m.stretch.max(s.abs());
            sum += s * s;
        }
        m.stretch_rms = (sum / paper.edges.len() as f64).sqrt();
        let t = paper.params.thickness;
        m.sunk = paper.x.iter().map(|p| t / 2.0 - p[2]).fold(0.0, f64::max);
        m.height = paper.x.iter().map(|p| p[2]).fold(0.0, f64::max) / t;
        m.speed = paper.v.iter().map(|v| len(*v)).fold(0.0, f64::max);
        m.contacts = paper.near.len();
        for &(v, ti, gap, side) in &paper.near {
            let q = paper.tris[ti as usize].map(|i| paper.x[i as usize]);
            let (c, bary) = closest(paper.x[v as usize], q);
            let u = sub(paper.x[v as usize], c);
            let n = cross(sub(q[1], q[0]), sub(q[2], q[0]));
            let n = mul(n, 1.0 / len(n).max(1e-12));
            let (told, side) = (side.abs() > 1.5, side.clamp(-1.0, 1.0));
            let over = bary.iter().all(|&b| b > 1e-4) || (told && len(sub(u, mul(n, dot(u, n)))) < 0.5 * gap);
            if over && side != 0.0 && dot(u, n) * side < 0.0 {
                m.through += 1;
            } else if len(u) < gap * 0.9 {
                m.pressed += 1;
            }
        }
        m
    }

    /// `read`, and the pose against the model's flat `state`; `turned` says the sheet lies
    /// turned over (`Paper::turn_over`) an odd number of times.
    pub fn against(paper: &Paper, model: &Model, state: usize, turned: bool) -> Meter {
        let mut m = Meter::read(paper);
        let flip = if turned { -1.0 } else { 1.0 };
        let place = |v: usize, f: usize| model.iso[state][f].apply(paper.rest[v]);
        for v in 0..paper.x.len() {
            let q = place(v, paper.vert_face[v] as usize);
            m.off = m.off.max(((paper.x[v][0] * flip - q[0]).powi(2) + (paper.x[v][1] - q[1]).powi(2)).sqrt());
        }
        // layers: under or over each triangle's middle, every other face that the state stacks
        // there must be on the side its rank says
        let mid = |t: &[u32; 3], f: usize| {
            let p: Vec<V2> = t.iter().map(|&v| place(v as usize, f)).collect();
            [(p[0][0] + p[1][0] + p[2][0]) / 3.0, (p[0][1] + p[1][1] + p[2][1]) / 3.0]
        };
        for (ti, t) in paper.tris.iter().enumerate() {
            let f = paper.tri_face[ti] as usize;
            let c = mid(t, f);
            let z = (paper.x[t[0] as usize][2] + paper.x[t[1] as usize][2] + paper.x[t[2] as usize][2]) / 3.0;
            for (tj, u) in paper.tris.iter().enumerate() {
                let g = paper.tri_face[tj] as usize;
                if g == f || model.rank[state][g] == model.rank[state][f] {
                    continue;
                }
                let p: Vec<V2> = u.iter().map(|&v| place(v as usize, g)).collect();
                let edge = |a: V2, b: V2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                let (e0, e1, e2) = (edge(p[0], p[1]), edge(p[1], p[2]), edge(p[2], p[0]));
                let area = e0 + e1 + e2;
                if area.abs() < 1e-12 || [e0, e1, e2].iter().any(|e| e / area < 0.05) {
                    continue;
                }
                let zu = (e1 * paper.x[u[0] as usize][2] + e2 * paper.x[u[1] as usize][2] + e0 * paper.x[u[2] as usize][2]) / area;
                m.pairs += 1;
                let above = model.rank[state][f] > model.rank[state][g];
                if ((z - zu) * flip > 0.0) != above {
                    m.misordered += 1;
                }
            }
        }
        m
    }
}

impl std::fmt::Display for Meter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "stretch {:.2}% (rms {:.2}%)  sunk {:.4}  height {:.1} sheets  speed {:.3}  off {:.3}  layers wrong {}/{}  through {} pressed {} of {}", self.stretch * 100.0, self.stretch_rms * 100.0, self.sunk, self.height, self.speed, self.off, self.misordered, self.pairs, self.through, self.pressed, self.contacts)
    }
}

/// The unit normal of each vertex (for drawing a sheet that curves).
pub fn normals(paper: &Paper) -> Vec<V3> {
    let mut n = vec![[0.0; 3]; paper.x.len()];
    for t in &paper.tris {
        let (a, b, c) = (paper.x[t[0] as usize], paper.x[t[1] as usize], paper.x[t[2] as usize]);
        let f = cross(sub(b, a), sub(c, a));
        for &v in t {
            n[v as usize] = add(n[v as usize], f);
        }
    }
    for v in &mut n {
        let l = len(*v).max(1e-12);
        *v = mul(*v, 1.0 / l);
    }
    n
}
