//! The traditional crane (orizuru), as a sequence of flat states.
//!
//! Frame: the paper is a diamond, centre at the origin, corners at (0, +-2) and (+-2, 0). The
//! preliminary base keeps the lower quadrant where it is: its closed point T is the origin, its
//! open point B is (0, -2), and the model is symmetric about the y axis from then on.

use crate::flat::{add, mul, sub, unit, Face, Fold, Iso, Sheet, V2};
use crate::sim::Guess;

pub const FRONT: u32 = 0b1000_0111;
pub const BACK: u32 = 0b0111_1000;
pub const PETAL_F: u32 = 1 << 8;
pub const PETAL_B: u32 = 1 << 9;
pub const NECK: u32 = 1 << 10;
pub const TAIL: u32 = 1 << 11;
pub const HEAD: u32 = 1 << 12;

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    /// Where on the axis the neck and tail turn up (y, between -2 and -k).
    pub pivot: f64,
    /// Lean of the neck and of the tail from the vertical, radians.
    pub neck: f64,
    pub tail: f64,
    /// Length of the head along the neck, and how far it turns down.
    pub head: f64,
    pub beak: f64,
    /// Height of the crease the wings fold down on (y, above the pivot).
    pub wing: f64,
}

impl Default for Shape {
    fn default() -> Self {
        Shape { pivot: -0.74, neck: 0.50, tail: 0.58, head: 0.34, beak: 2.2, wing: -0.30 }
    }
}

#[derive(Clone, Debug)]
pub struct Step {
    pub name: &'static str,
    pub from: usize,
    pub to: usize,
    pub guess: Guess,
    /// Folded with the paper turned over (the fold is made on its back).
    pub back: bool,
}

/// Frames solved per step, and the units a baked coordinate is stored in (examples/bake.rs).
pub const FRAMES: usize = 24;
pub const SCALE: f64 = 7000.0;

/// A check of the mesh a bake was made for: its counts and its paper, so a stale bake is refused.
pub fn check(model: &crate::mesh::Model) -> u32 {
    let mut h = 2166136261u32;
    let mut eat = |n: u32| {
        for b in n.to_le_bytes() {
            h = (h ^ u32::from(b)).wrapping_mul(16777619);
        }
    };
    eat(model.paper.len() as u32);
    eat(model.tris.len() as u32);
    eat(model.states as u32);
    for p in &model.paper {
        eat((p[0] * 1e5).round() as i32 as u32);
        eat((p[1] * 1e5).round() as i32 as u32);
    }
    for t in &model.tris {
        for &v in t {
            eat(v);
        }
    }
    h
}

pub struct Crane {
    pub sheet: Sheet,
    pub steps: Vec<Step>,
}

fn tri(f: &Face) -> u32 {
    let c = f.paper_centroid();
    let a = c[1].atan2(c[0]).to_degrees().rem_euclid(360.0);
    1 << (((a / 45.0).floor() as u32 + 3) % 8)
}

pub fn crane(shape: Shape) -> Crane {
    let k = 2.0 - 2f64.sqrt();
    let mut s = Sheet::new(&[[0.0, -2.0], [2.0, 0.0], [0.0, 2.0], [-2.0, 0.0]]);
    let mut steps: Vec<Step> = Vec::new();
    let all = |_: &Face| true;
    s.record();
    // (`back`: the step is folded with the paper turned over, on its other side)
    let mark_side = |s: &mut Sheet, steps: &mut Vec<Step>, name: &'static str, back: bool| {
        s.record();
        steps.push(Step { name, from: s.states - 2, to: s.states - 1, guess: Guess::Tree, back });
    };
    let mark = |s: &mut Sheet, steps: &mut Vec<Step>, name: &'static str| mark_side(s, steps, name, false);

    // the four creases of the preliminary base: diagonals as valleys, then the other two from
    // the other side
    let creases: [(V2, V2, V2, bool, &str, &str); 4] = [
        ([-2.0, 0.0], [2.0, 0.0], [0.0, -1.0], false, "fold corner to corner", "open"),
        ([0.0, -2.0], [0.0, 2.0], [-1.0, 0.0], false, "fold the other diagonal", "open"),
        ([-1.0, -1.0], [1.0, 1.0], [1.0, -1.0], true, "fold edge to edge", "open"),
        ([-1.0, 1.0], [1.0, -1.0], [-1.0, -1.0], true, "fold the other way", "open"),
    ];
    for (a, b, side, mountain, name, open) in creases {
        let flat = s.states - 1;
        s.fold(&Fold { a, b, side, through: &all, piece: &all, mountain, tag: 0 });
        mark_side(&mut s, &mut steps, name, mountain);
        s.restore(flat);
        mark_side(&mut s, &mut steps, open, mountain);
    }
    for f in &mut s.faces {
        f.tags = tri(f);
    }

    // collapse: the lower quadrant stays, the rest folds behind it
    let (rx, r0, rn) = (Iso::reflection([0.0, 0.0], [1.0, 1.0]), Iso::reflection([0.0, 0.0], [1.0, 0.0]), Iso::reflection([0.0, 0.0], [1.0, -1.0]));
    let i2 = rn;
    let i3 = r0.then(&i2);
    let i4 = rx.then(&i3);
    let i7 = rx;
    let i6 = r0.then(&i7);
    let poses = [(Iso::ID, 3), (Iso::ID, 3), (i2, 2), (i3, 1), (i4, 0), (i4, 0), (i6, 1), (i7, 2)];
    for f in &mut s.faces {
        let (iso, key) = poses[f.tags.trailing_zeros() as usize];
        f.iso = iso;
        f.key = key;
    }
    mark_side(&mut s, &mut steps, "collapse into the square base", true);

    let (kl, kr, b, b2): (V2, V2, V2, V2) = ([-k, -k], [k, -k], [0.0, -2.0], [0.0, 2.0 - 2.0 * k]);
    let (ll, rr): (V2, V2) = ([-1.0, 1.0 - 2.0 * k], [1.0, 1.0 - 2.0 * k]);
    // A petal fold is three reflections: the front layer up, its sides in, the layer behind in.
    // It is made on creases put in first, as it is taught: the two lower edges of the flap are
    // folded to the centre line (each is two layers, the front one and the one behind it), the
    // top corner is folded down over them, and all three are opened again. The back is folded
    // with the paper turned over, where the sheet's right is on the left.
    let top: V2 = [0.0, 0.0];
    for (group, tag, mountain, left, right, names) in [
        (0b11u32, PETAL_F, false, (1u32, 1u32 << 7), (2u32, 4u32), ["crease the front, left edge", "crease the front, right edge", "crease the front, top corner", "open the front, top corner", "open the front, edges", "petal fold the front"]),
        (0b11_0000, PETAL_B, true, (1 << 5, 1 << 6), (1 << 4, 1 << 3), ["crease the back, left edge", "crease the back, right edge", "crease the back, top corner", "open the back, top corner", "open the back, edges", "petal fold the back"]),
    ] {
        let base = s.states - 1;
        let sides = [(left, kl, [-1.0, -1.0]), (right, kr, [1.0, -1.0])];
        let order = if mountain { [1, 0] } else { [0, 1] };
        for (n, &i) in order.iter().enumerate() {
            let (tris, k_pt, corner): ((u32, u32), V2, V2) = sides[i];
            let flap = move |f: &Face| f.tags & (tris.0 | tris.1) != 0;
            s.fold(&Fold { a: b, b: k_pt, side: corner, through: &flap, piece: &all, mountain, tag: 0 });
            mark_side(&mut s, &mut steps, names[n], mountain);
        }
        let creased = s.states - 1;
        s.fold(&Fold { a: kl, b: kr, side: top, through: &all, piece: &all, mountain, tag: 0 });
        mark_side(&mut s, &mut steps, names[2], mountain);
        s.restore(creased);
        mark_side(&mut s, &mut steps, names[3], mountain);
        s.restore(base);
        mark_side(&mut s, &mut steps, names[4], mountain);
        let lower = move |f: &Face| f.tags & group != 0;
        s.fold(&Fold { a: kl, b: kr, side: b, through: &lower, piece: &all, mountain, tag });
        for (side_tris, k_pt, flipped, low) in [(left, kl, ll, [-1.0, -1.0]), (right, kr, rr, [1.0, -1.0])] {
            let wing = move |f: &Face| f.tags & side_tris.0 != 0 && f.has(tag);
            s.fold(&Fold { a: k_pt, b: b2, side: flipped, through: &wing, piece: &all, mountain, tag: 0 });
            let behind = move |f: &Face| f.tags & side_tris.1 != 0;
            s.fold(&Fold { a: k_pt, b, side: low, through: &behind, piece: &all, mountain, tag: 0 });
        }
        mark_side(&mut s, &mut steps, names[5], mountain);
    }

    // narrow the legs: the lower edges of the front, then of the back, to the centre
    // (one edge at a time, the left one as the folder sees it first: the back is folded with
    // the paper turned over, where the sheet's right is on the left)
    for (group, mountain, sides) in [
        (FRONT, false, [(kl, "narrow the front, left edge"), (kr, "narrow the front, right edge")]),
        (BACK, true, [(kr, "narrow the back, left edge"), (kl, "narrow the back, right edge")]),
    ] {
        for (k_pt, name) in sides {
            let d = unit(add(unit(sub(k_pt, b)), [0.0, 1.0]));
            let layers = move |f: &Face| f.tags & group != 0;
            s.fold(&Fold { a: b, b: add(b, d), side: k_pt, through: &layers, piece: &all, mountain, tag: 0 });
            mark_side(&mut s, &mut steps, name, mountain);
        }
    }

    // neck and tail: inside reverse folds about a point of the axis
    let p: V2 = [0.0, shape.pivot];
    let front = |f: &Face| f.tags & FRONT != 0;
    for (sign, lean, tag, name) in [(-1.0, shape.neck, NECK, "reverse fold the neck"), (1.0, shape.tail, TAIL, "reverse fold the tail")] {
        let up: V2 = [sign * lean.sin(), lean.cos()];
        let d = unit(add([0.0, -1.0], up));
        let half = move |f: &Face| sign * f.centroid()[0] > 1e-9;
        s.reverse(&Fold { a: p, b: add(p, d), side: [sign * 0.02, -1.9], through: &half, piece: &all, mountain: false, tag }, &front);
        mark(&mut s, &mut steps, name);
        steps.last_mut().unwrap().guess = Guess::Reverse { pivot: p, from: [0.0, -1.0], to: up, front: FRONT };
    }

    // head: one more reverse fold near the tip of the neck
    let up: V2 = [-shape.neck.sin(), shape.neck.cos()];
    let reach = 2.0 + shape.pivot;
    let at = add(p, mul(up, reach - shape.head));
    let (c, sn) = (shape.beak.cos(), shape.beak.sin());
    let down: V2 = [up[0] * c - up[1] * sn, up[0] * sn + up[1] * c];
    let d = unit(add(up, down));
    let neck = |f: &Face| f.has(NECK);
    s.reverse(&Fold { a: at, b: add(at, d), side: add(p, mul(up, reach)), through: &neck, piece: &all, mountain: false, tag: HEAD }, &front);
    mark(&mut s, &mut steps, "reverse fold the head");
    steps.last_mut().unwrap().guess = Guess::Reverse { pivot: at, from: up, to: down, front: FRONT };

    // wings: the two large flaps fold down over the body, one to each side. Half way through,
    // they are level: that is the finished crane.
    let (wl, wr): (V2, V2) = ([-1.0, shape.wing], [1.0, shape.wing]);
    // (the flaps the petal folds raised, and nothing else: the layers between them, around the
    // centre of the sheet, are the crane's back and stay standing. Folded down with the wings,
    // the one point they all share was pulled two ways.)
    for (petal, mountain) in [(PETAL_F, false), (PETAL_B, true)] {
        let flap = move |f: &Face| f.has(petal);
        s.fold(&Fold { a: wl, b: wr, side: [0.0, 1.0], through: &flap, piece: &all, mountain, tag: 0 });
    }
    mark(&mut s, &mut steps, "fold the wings down");

    Crane { sheet: s, steps }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Model;

    #[test]
    fn the_paper_is_never_torn() {
        let c = crane(Shape::default());
        let (gap, state) = c.sheet.tear();
        assert!(gap < 1e-9, "a shared edge opens by {gap} in state {state}");
    }

    #[test]
    fn the_mesh_conforms() {
        let c = crane(Shape::default());
        let m = Model::build(&c.sheet);
        println!("{} faces, {} vertices, {} triangles, {} hinges, {} states", m.faces, m.paper.len(), m.tris.len(), m.hinges.len(), m.states);
        for s in 0..m.states {
            let x = m.flat(s);
            for (i, j, l0) in &m.edges {
                let (a, b) = (x[*i as usize], x[*j as usize]);
                let l = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
                assert!((l - l0).abs() < 1e-7, "state {s}: edge {i}-{j} is {l}, paper {l0}");
            }
        }
    }
}
