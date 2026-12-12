//! The motion between two flat states: a kinematic guess, then paper physics.
//!
//! The guess moves every face rigidly: it turns about the creases that join it to paper that
//! stays, each crease opening in proportion to time (the tree kinematics of rigid origami). Real
//! folds are rarely rigid, so the guess tears along the creases the tree does not follow. The
//! corrector (XPBD, quasi-static) then finds the nearest sheet that is still paper: edges keep
//! their length exactly, faces stay flat but may bend a little, creases are free hinges. What is
//! left of the tear becomes the curl a hand-held sheet shows in the middle of a petal fold.

use crate::mesh::{Hinge, Model, V3};

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn axpy(x: &mut V3, a: f64, g: V3) {
    x[0] += a * g[0];
    x[1] += a * g[1];
    x[2] += a * g[2];
}

/// The fold angle of a hinge and its gradient at the four vertices (a, b, p, q).
/// Positive is a valley: the paper's top sides turn toward each other.
pub fn dihedral(x: &[V3], h: &Hinge) -> (f64, [V3; 4]) {
    let (x1, x2, x3, x4) = (x[h.a as usize], x[h.b as usize], x[h.p as usize], x[h.q as usize]);
    let e = sub(x4, x3);
    let n1 = cross(sub(x1, x3), sub(x1, x4));
    let n2 = cross(sub(x2, x4), sub(x2, x3));
    let (l, a1, a2) = (dot(e, e).sqrt(), dot(n1, n1), dot(n2, n2));
    if l < 1e-12 || a1 < 1e-24 || a2 < 1e-24 {
        return (0.0, [[0.0; 3]; 4]);
    }
    let theta = -(dot(cross(n1, n2), e) / l).atan2(dot(n1, n2));
    let (s1, s2) = (l / a1, l / a2);
    let g1 = [n1[0] * s1, n1[1] * s1, n1[2] * s1];
    let g2 = [n2[0] * s2, n2[1] * s2, n2[2] * s2];
    let (c13, c14) = (dot(sub(x1, x4), e) / (l * a1), -dot(sub(x1, x3), e) / (l * a1));
    let (c23, c24) = (dot(sub(x2, x4), e) / (l * a2), -dot(sub(x2, x3), e) / (l * a2));
    let g3 = [n1[0] * c13 + n2[0] * c23, n1[1] * c13 + n2[1] * c23, n1[2] * c13 + n2[2] * c23];
    let g4 = [n1[0] * c14 + n2[0] * c24, n1[1] * c14 + n2[1] * c24, n1[2] * c14 + n2[2] * c24];
    (theta, [g1, g2, g3, g4])
}

/// A rigid motion, `p -> r p + t`.
#[derive(Clone, Copy, Debug)]
pub struct Rigid {
    pub r: [f64; 9],
    pub t: V3,
}

impl Rigid {
    pub const ID: Rigid = Rigid { r: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], t: [0.0; 3] };

    pub fn apply(&self, p: V3) -> V3 {
        let r = &self.r;
        [r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + self.t[0], r[3] * p[0] + r[4] * p[1] + r[5] * p[2] + self.t[1], r[6] * p[0] + r[7] * p[1] + r[8] * p[2] + self.t[2]]
    }
    /// The turn by `angle` (right-handed) about the line through `a` along `d`.
    pub fn about(a: V3, d: V3, angle: f64) -> Rigid {
        let l = dot(d, d).sqrt();
        let (x, y, z) = (d[0] / l, d[1] / l, d[2] / l);
        let (c, s) = (angle.cos(), angle.sin());
        let k = 1.0 - c;
        let r = [c + x * x * k, x * y * k - z * s, x * z * k + y * s, y * x * k + z * s, c + y * y * k, y * z * k - x * s, z * x * k - y * s, z * y * k + x * s, c + z * z * k];
        let ra = Rigid { r, t: [0.0; 3] }.apply(a);
        Rigid { r, t: sub(a, ra) }
    }
    /// `inner` first, then `self`.
    pub fn after(&self, inner: &Rigid) -> Rigid {
        let (a, b) = (&self.r, &inner.r);
        let mut r = [0.0; 9];
        for i in 0..3 {
            for j in 0..3 {
                r[i * 3 + j] = a[i * 3] * b[j] + a[i * 3 + 1] * b[3 + j] + a[i * 3 + 2] * b[6 + j];
            }
        }
        Rigid { r, t: self.apply(inner.t) }
    }
}

/// How a fold is guessed.
#[derive(Clone, Copy, Debug)]
pub enum Guess {
    /// Faces turn about the creases that lead back to still paper.
    Tree,
    /// An inside reverse fold: the tip swings in the plane about `pivot`, from the direction
    /// `from` to `to`, while its two halves open like a book and close the other way round.
    /// `front` is the tag mask of the half nearer the viewer.
    Reverse { pivot: [f64; 2], from: [f64; 2], to: [f64; 2], front: u32 },
}

#[derive(Clone, Copy)]
pub struct Params {
    /// Compliance of the pull toward the guess.
    pub follow: f64,
    /// Compliance of an edge inside a face (a crease that is flat before and after counts as one).
    pub facet: f64,
    pub iterations: usize,
    pub substeps: usize,
}

impl Default for Params {
    fn default() -> Self {
        Params { follow: 0.05, facet: 1e-3, iterations: 80, substeps: 4 }
    }
}

/// The guess of one fold: for every face, its parent crease in the tree.
pub struct Fold<'m> {
    pub model: &'m Model,
    pub from: usize,
    pub to: usize,
    rest: Vec<V3>,
    /// Faces in the order their motion can be composed (parents first), with
    /// (face, parent, axis point, axis direction, angle at the end).
    chain: Vec<(usize, usize, V3, V3, f64)>,
    still: Vec<bool>,
    guess: Guess,
    /// Which faces touch each vertex.
    around: Vec<Vec<u32>>,
    /// Hinges held flat through this fold.
    pub flat: Vec<usize>,
}

impl<'m> Fold<'m> {
    pub fn new(model: &'m Model, from: usize, to: usize, guess: Guess) -> Fold<'m> {
        let m = model;
        let rest = m.flat(from);
        let still: Vec<bool> = (0..m.faces).map(|f| m.iso[from][f].near(&m.iso[to][f])).collect();
        let mut depth: Vec<Option<usize>> = still.iter().map(|s| s.then_some(0)).collect();
        let mut chain = Vec::new();
        let mut d = 0;
        loop {
            // every unplaced face next to the last ring, through its longest shared crease
            let mut best: Vec<Option<(f64, usize, V3, V3, f64)>> = vec![None; m.faces];
            for h in &m.hinges {
                if h.fa == h.fb {
                    continue;
                }
                let delta = m.angle(to, h) - m.angle(from, h);
                let (p, q) = (rest[h.p as usize], rest[h.q as usize]);
                for (child, parent, sign) in [(h.fb as usize, h.fa as usize, -1.0), (h.fa as usize, h.fb as usize, 1.0)] {
                    if depth[child].is_none() && depth[parent] == Some(d) && best[child].map_or(true, |b| h.rest > b.0) {
                        best[child] = Some((h.rest, parent, p, sub(q, p), sign * delta));
                    }
                }
            }
            let mut any = false;
            for (f, b) in best.iter().enumerate() {
                if let Some((_, parent, p, dir, angle)) = b {
                    depth[f] = Some(d + 1);
                    chain.push((f, *parent, *p, *dir, *angle));
                    any = true;
                }
            }
            if !any {
                break;
            }
            d += 1;
        }
        let mut around = vec![Vec::new(); m.paper.len()];
        for (t, tri) in m.tris.iter().enumerate() {
            for &v in tri {
                if !around[v as usize].contains(&m.tri_face[t]) {
                    around[v as usize].push(m.tri_face[t]);
                }
            }
        }
        let flat = (0..m.hinges.len()).filter(|&k| {
            let h = &m.hinges[k];
            h.fa == h.fb || (m.angle(from, h) == 0.0 && m.angle(to, h) == 0.0)
        }).collect();
        Fold { model, from, to, rest, chain, still, guess, around, flat }
    }

    /// Where the guess puts every vertex at time `t` in 0..1.
    pub fn at(&self, t: f64) -> Vec<V3> {
        let m = self.model;
        let mut pose = vec![Rigid::ID; m.faces];
        match self.guess {
            Guess::Tree => {
                for (f, parent, p, dir, angle) in &self.chain {
                    pose[*f] = pose[*parent].after(&Rigid::about(*p, *dir, angle * t));
                }
            }
            Guess::Reverse { pivot, from, to, front } => {
                let p = [pivot[0], pivot[1], 0.0];
                let turn = (from[0] * to[1] - from[1] * to[0]).atan2(from[0] * to[0] + from[1] * to[1]);
                let swing = Rigid::about(p, [0.0, 0.0, 1.0], turn * t);
                let spine = swing.apply([pivot[0] + from[0], pivot[1] + from[1], 0.0]);
                let dir = sub(spine, p);
                for f in 0..m.faces {
                    if self.still[f] {
                        continue;
                    }
                    // the half nearer the viewer opens toward the viewer
                    let side = if m.tags[f] & front != 0 { 1.0 } else { -1.0 };
                    let c = self.centre(f);
                    let probe = Rigid::about(p, [from[0], from[1], 0.0], 0.1).apply(c);
                    let sign = if probe[2] * side > 0.0 { 1.0 } else { -1.0 };
                    pose[f] = Rigid::about(p, dir, sign * std::f64::consts::PI * t).after(&swing);
                }
            }
        }
        self.rest.iter().enumerate().map(|(v, r)| {
            let faces = &self.around[v];
            let mut s = [0.0; 3];
            for &f in faces {
                axpy(&mut s, 1.0 / faces.len() as f64, pose[f as usize].apply(*r));
            }
            s
        }).collect()
    }

    fn centre(&self, f: usize) -> V3 {
        let m = self.model;
        let (mut s, mut n) = ([0.0; 3], 0.0);
        for (t, tri) in m.tris.iter().enumerate() {
            if m.tri_face[t] as usize == f {
                for &v in tri {
                    axpy(&mut s, 1.0, self.rest[v as usize]);
                    n += 1.0;
                }
            }
        }
        [s[0] / n, s[1] / n, s[2] / n]
    }

    /// How far apart the guess puts the copies of a vertex its faces share, at worst.
    pub fn tear(&self, t: f64) -> f64 {
        let m = self.model;
        let mut pose = vec![Rigid::ID; m.faces];
        if let Guess::Tree = self.guess {
            for (f, parent, p, dir, angle) in &self.chain {
                pose[*f] = pose[*parent].after(&Rigid::about(*p, *dir, angle * t));
            }
        }
        let mut worst: f64 = 0.0;
        for (v, r) in self.rest.iter().enumerate() {
            let at: Vec<V3> = self.around[v].iter().map(|&f| pose[f as usize].apply(*r)).collect();
            for a in &at {
                for b in &at {
                    let d = sub(*a, *b);
                    worst = worst.max(dot(d, d).sqrt());
                }
            }
        }
        worst
    }
}

pub struct Solver<'m> {
    pub model: &'m Model,
    pub x: Vec<V3>,
    pub params: Params,
}

impl<'m> Solver<'m> {
    pub fn new(model: &'m Model, state: usize, params: Params) -> Solver<'m> {
        Solver { model, x: model.flat(state), params }
    }

    fn lengths(&mut self) {
        for (i, j, l0) in &self.model.edges {
            let (i, j) = (*i as usize, *j as usize);
            let d = sub(self.x[i], self.x[j]);
            let l = dot(d, d).sqrt();
            if l < 1e-12 {
                continue;
            }
            let s = -(l - l0) / (2.0 * l);
            axpy(&mut self.x[i], s, d);
            axpy(&mut self.x[j], -s, d);
        }
    }

    /// One quasi-static step: the nearest paper to `goal`.
    pub fn step(&mut self, goal: &[V3], flat: &[usize]) {
        let m = self.model;
        let mut lambda = vec![0.0; m.hinges.len()];
        let mut pull = vec![[0.0f64; 3]; self.x.len()];
        let a = self.params.follow;
        for _ in 0..self.params.iterations {
            for v in 0..self.x.len() {
                for c in 0..3 {
                    let dl = -((self.x[v][c] - goal[v][c]) + a * pull[v][c]) / (1.0 + a);
                    pull[v][c] += dl;
                    self.x[v][c] += dl;
                }
            }
            for &k in flat {
                let h = m.hinges[k];
                let (theta, g) = dihedral(&self.x, &h);
                let alpha = self.params.facet / h.rest;
                let ids = [h.a as usize, h.b as usize, h.p as usize, h.q as usize];
                let denom: f64 = (0..4).map(|n| dot(g[n], g[n])).sum::<f64>() + alpha;
                if denom < 1e-18 {
                    continue;
                }
                let dl = -(theta.clamp(-0.3, 0.3) + alpha * lambda[k]) / denom;
                lambda[k] += dl;
                for n in 0..4 {
                    axpy(&mut self.x[ids[n]], dl, g[n]);
                }
            }
            // the paper does not stretch: lengths have the last word
            for _ in 0..4 {
                self.lengths();
            }
        }
    }

    /// Folds along `fold` in `frames` frames, calling `emit` with each frame's positions (the
    /// first is the start, the last the end).
    pub fn run(&mut self, fold: &Fold, frames: usize, mut emit: impl FnMut(usize, &[V3])) {
        self.x = fold.at(0.0);
        emit(0, &self.x);
        for f in 1..=frames {
            for s in 1..=self.params.substeps {
                let t = ((f - 1) as f64 + s as f64 / self.params.substeps as f64) / frames as f64;
                let goal = fold.at(t);
                self.step(&goal, &fold.flat);
            }
            emit(f, &self.x);
        }
    }

    /// The largest relative stretch of an edge, and the largest bend of a hinge held flat (rad).
    pub fn error(&self, flat: &[usize]) -> (f64, f64) {
        let mut stretch: f64 = 0.0;
        for (i, j, l0) in &self.model.edges {
            let d = sub(self.x[*i as usize], self.x[*j as usize]);
            stretch = stretch.max((dot(d, d).sqrt() - l0).abs() / l0);
        }
        let mut bend: f64 = 0.0;
        for &k in flat {
            bend = bend.max(dihedral(&self.x, &self.model.hinges[k]).0.abs());
        }
        (stretch, bend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_matches_finite_differences() {
        let x: Vec<V3> = vec![[0.1, 1.0, 0.3], [0.2, -0.9, 0.5], [-1.0, 0.05, 0.0], [1.1, -0.1, 0.2]];
        // triangles (a, p, q) and (b, q, p)
        let h = Hinge { a: 0, b: 1, p: 2, q: 3, fa: 0, fb: 1, rest: 1.0 };
        let (_, g) = dihedral(&x, &h);
        let ids = [0usize, 1, 2, 3];
        for n in 0..4 {
            for c in 0..3 {
                let mut xp = x.clone();
                let mut xm = x.clone();
                xp[ids[n]][c] += 1e-6;
                xm[ids[n]][c] -= 1e-6;
                let fd = (dihedral(&xp, &h).0 - dihedral(&xm, &h).0) / 2e-6;
                assert!((fd - g[n][c]).abs() < 1e-5, "node {n} axis {c}: {fd} vs {}", g[n][c]);
            }
        }
    }

    #[test]
    fn valley_is_positive() {
        // paper in the xy plane, top = +z; the hinge is the y axis; both sides lifted = a valley
        let x: Vec<V3> = vec![[-1.0, 0.0, 0.5], [1.0, 0.0, 0.5], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]];
        // (a, p, q) = (left, top, bottom) is counter-clockwise seen from +z
        let h = Hinge { a: 0, b: 1, p: 3, q: 2, fa: 0, fb: 1, rest: 1.0 };
        assert!(dihedral(&x, &h).0 > 0.1, "{}", dihedral(&x, &h).0);
    }
}
