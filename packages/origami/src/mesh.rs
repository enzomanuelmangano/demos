//! The crease pattern as one conforming triangle mesh, with every recorded state on it.

use crate::flat::{add, dot, len, mul, sub, Iso, Sheet, V2};
use std::collections::HashMap;

pub type V3 = [f64; 3];

/// An interior edge and the two triangles that meet on it.
#[derive(Clone, Copy, Debug)]
pub struct Hinge {
    /// The edge, oriented so that triangle `ta` = (a, p, q) and `tb` = (b, q, p), both
    /// counter-clockwise on the paper.
    pub p: u32,
    pub q: u32,
    pub a: u32,
    pub b: u32,
    pub fa: u32,
    pub fb: u32,
    pub rest: f64,
}

pub struct Model {
    pub paper: Vec<V2>,
    pub tris: Vec<[u32; 3]>,
    pub tri_face: Vec<u32>,
    /// One face containing each vertex (any state's position can be read through it).
    pub vert_face: Vec<u32>,
    pub faces: usize,
    pub states: usize,
    /// `[state][face]`
    pub iso: Vec<Vec<Iso>>,
    /// `[state][face]`, dense: 0 is the bottom of the stack.
    pub rank: Vec<Vec<u32>>,
    /// `[state][face]`: how many sheets lie under the face where the stack under it is
    /// deepest, less half the height of the whole stack (so the stack is centred on z = 0).
    pub level: Vec<Vec<f64>>,
    pub hinges: Vec<Hinge>,
    /// Every mesh edge once, with its paper length.
    pub edges: Vec<(u32, u32, f64)>,
    pub tags: Vec<u32>,
}

fn quant(p: V2) -> (i64, i64) {
    ((p[0] * 1e6).round() as i64, (p[1] * 1e6).round() as i64)
}

impl Model {
    pub fn build(sheet: &Sheet) -> Model {
        let mut index: HashMap<(i64, i64), u32> = HashMap::new();
        let mut paper: Vec<V2> = Vec::new();
        let mut id = |p: V2, paper: &mut Vec<V2>| -> u32 {
            *index.entry(quant(p)).or_insert_with(|| {
                paper.push(p);
                (paper.len() - 1) as u32
            })
        };
        let outlines: Vec<Vec<u32>> = sheet.faces.iter().map(|f| f.poly.iter().map(|p| id(*p, &mut paper)).collect()).collect();
        let corners = paper.len();
        let mut tris = Vec::new();
        let mut tri_face = Vec::new();
        let mut vert_face = vec![u32::MAX; corners];
        for (fi, outline) in outlines.iter().enumerate() {
            // vertices of other faces that sit inside one of this face's edges
            let mut ring: Vec<u32> = Vec::new();
            for e in 0..outline.len() {
                let (i, j) = (outline[e], outline[(e + 1) % outline.len()]);
                let (a, b) = (paper[i as usize], paper[j as usize]);
                let d = sub(b, a);
                let l = len(d);
                let dir = mul(d, 1.0 / l);
                let mut on: Vec<(f64, u32)> = (0..corners as u32)
                    .filter(|&v| v != i && v != j)
                    .filter_map(|v| {
                        let r = sub(paper[v as usize], a);
                        let t = dot(r, dir);
                        let off = (r[0] * dir[1] - r[1] * dir[0]).abs();
                        (off < 1e-6 && t > 1e-6 && t < l - 1e-6).then_some((t, v))
                    })
                    .collect();
                on.sort_by(|x, y| x.0.partial_cmp(&y.0).unwrap());
                ring.push(i);
                ring.extend(on.iter().map(|x| x.1));
            }
            for &v in &ring {
                vert_face[v as usize] = fi as u32;
            }
            if ring.len() == 3 {
                tris.push([ring[0], ring[1], ring[2]]);
                tri_face.push(fi as u32);
            } else {
                let c = mul(ring.iter().fold([0.0, 0.0], |s, &v| add(s, paper[v as usize])), 1.0 / ring.len() as f64);
                paper.push(c);
                vert_face.push(fi as u32);
                let ci = (paper.len() - 1) as u32;
                for e in 0..ring.len() {
                    tris.push([ci, ring[e], ring[(e + 1) % ring.len()]]);
                    tri_face.push(fi as u32);
                }
            }
        }

        let faces = sheet.faces.len();
        let states = sheet.states;
        let mut iso = vec![Vec::with_capacity(faces); states];
        let mut rank = vec![Vec::with_capacity(faces); states];
        for s in 0..states {
            let mut keys: Vec<i32> = sheet.faces.iter().map(|f| f.hist[s].key).collect();
            keys.sort_unstable();
            keys.dedup();
            for f in &sheet.faces {
                iso[s].push(f.hist[s].iso);
                rank[s].push(keys.binary_search(&f.hist[s].key).unwrap() as u32);
            }
        }
        let mut level = vec![vec![0.0; faces]; states];
        for s in 0..states {
            let polys: Vec<Vec<V2>> = sheet.faces.iter().map(|f| f.poly.iter().map(|p| f.hist[s].iso.apply(*p)).collect()).collect();
            let mut order: Vec<usize> = (0..faces).collect();
            order.sort_by_key(|&f| rank[s][f]);
            let mut depth = vec![0u32; faces];
            for (n, &f) in order.iter().enumerate() {
                depth[f] = order[..n].iter().filter(|&&g| rank[s][g] < rank[s][f] && crate::flat::overlap(&polys[f], &polys[g])).map(|&g| depth[g] + 1).max().unwrap_or(0);
            }
            let top = depth.iter().copied().max().unwrap_or(0) as f64;
            for f in 0..faces {
                level[s][f] = depth[f] as f64 - top / 2.0;
            }
        }

        let mut by_edge: HashMap<(u32, u32), Vec<(u32, u32)>> = HashMap::new();
        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (p, q, o) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                by_edge.entry((p.min(q), p.max(q))).or_default().push((ti as u32, o));
            }
        }
        let mut hinges = Vec::new();
        let mut edges = Vec::new();
        let mut keys: Vec<_> = by_edge.keys().copied().collect();
        keys.sort_unstable();
        for key in keys {
            let around = &by_edge[&key];
            let l = len(sub(paper[key.0 as usize], paper[key.1 as usize]));
            edges.push((key.0, key.1, l));
            assert!(around.len() <= 2, "an edge with {} triangles", around.len());
            if around.len() == 2 {
                let (ta, a) = around[0];
                let (tb, b) = around[1];
                // orient p -> q the way triangle ta runs
                let t = tris[ta as usize];
                let k = (0..3).find(|&k| t[k] == a).unwrap();
                let (p, q) = (t[(k + 1) % 3], t[(k + 2) % 3]);
                hinges.push(Hinge { p, q, a, b, fa: tri_face[ta as usize], fb: tri_face[tb as usize], rest: l });
            }
        }
        Model { paper, tris, tri_face, vert_face, faces, states, iso, rank, level, hinges, edges, tags: sheet.faces.iter().map(|f| f.tags).collect() }
    }

    /// Where every vertex is in a recorded state, in the folded plane (z = 0).
    pub fn flat(&self, state: usize) -> Vec<V3> {
        self.paper.iter().zip(&self.vert_face).map(|(p, &f)| {
            let q = self.iso[state][f as usize].apply(*p);
            [q[0], q[1], 0.0]
        }).collect()
    }

    /// The fold angle of a hinge in a recorded state: 0 flat, +pi a valley (the top sides of the
    /// paper meet), -pi a mountain.
    pub fn angle(&self, state: usize, h: &Hinge) -> f64 {
        let (fa, fb) = (h.fa as usize, h.fb as usize);
        let (ia, ib) = (self.iso[state][fa].flipped(), self.iso[state][fb].flipped());
        if ia == ib {
            return 0.0;
        }
        let (up, down) = if ia { (fb, fa) } else { (fa, fb) };
        if self.rank[state][down] > self.rank[state][up] { std::f64::consts::PI } else { -std::f64::consts::PI }
    }
}
