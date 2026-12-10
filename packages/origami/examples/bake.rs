//! Solves every step of the crane and writes the paper's motion as one file, for the demo to
//! play (gpu/src/origami_crane.rs): solving takes a tenth of a second a step, too long for a frame.
//!
//!   cargo run -p origami --release --example bake -- gpu/src/origami_crane.bake
//!
//! Layout, little endian: "ORIG", u32 vertices, u32 steps, u32 frames a step, u32 a check of
//! the mesh (`origami::crane::check`); then for each step, each of its frames + 1 samples,
//! each vertex: x, y, z as i16, in units of 1 / SCALE; then for each step the seconds it
//! takes to play, f32 (`origami::play::Scene::durations`).
use origami::crane::{check, crane, Shape, FRAMES, SCALE};
use origami::mesh::Model;
use origami::sim::{Fold, Guess, Params, Solver};

fn main() {
    let path = std::env::args().nth(1).expect("bake <file>");
    let crane = crane(Shape::default());
    let model = Model::build(&crane.sheet);
    let mut out: Vec<u8> = b"ORIG".to_vec();
    for n in [model.paper.len() as u32, crane.steps.len() as u32, FRAMES as u32, check(&model)] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    for step in &crane.steps {
        let fold = Fold::new(&model, step.from, step.to, step.guess);
        let mut solver = Solver::new(&model, step.from, Params::default());
        let mut frames: Vec<Vec<[f64; 3]>> = Vec::new();
        solver.run(&fold, FRAMES, |_, x| frames.push(x.to_vec()));
        assert_eq!(frames.len(), FRAMES + 1, "{}: one sample per frame and the start", step.name);
        // The solver lets a face give a little (it is springs): pulled back to pieces of paper,
        // or the paper reads as faceted part way through (`STRAIN=1` prints how much).
        if !matches!(step.guess, Guess::Reverse { .. }) {
            let before = strain(&model, &frames);
            rigidify(&model, &mut frames);
            if std::env::var("STRAIN").is_ok() {
                println!("{:>2} {:<30} strain {:.4} -> {:.4}", step.from, step.name, before, strain(&model, &frames));
            }
        }
        // A reverse fold is played as the point turning over its crease in one piece, the rest
        // still: the one rigid motion that keeps the crease where it is, so no face is ever
        // stretched or squeezed flat on the way (a swing in the plane collapses the point's faces
        // half way, and their layers jump). It turns under the model, the side the camera does
        // not see: the point ends between the layers, and coming from above it would land on
        // the layer it has to go under and then sink through it. The model rests on its lowest
        // point, so it rises as the point swings under it, as if picked up. Solved, the whole
        // model opens like a book to let the point through, and its layers cut through each other.
        if let Guess::Reverse { pivot, from, to, .. } = step.guess {
            let d = { let v = [from[0] + to[0], from[1] + to[1]]; let l = (v[0] * v[0] + v[1] * v[1]).sqrt(); [v[0] / l, v[1] / l] };
            let (start, end) = (model.flat(step.from), model.flat(step.to));
            for (k, frame) in frames.iter_mut().enumerate() {
                // (linear: the demo eases the step as it plays it)
                let turn = std::f64::consts::PI * k as f64 / FRAMES as f64;
                for v in 0..start.len() {
                    let (p, q) = (start[v], end[v]);
                    frame[v] = p;
                    if ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() < 1e-9 {
                        continue;
                    }
                    let rel = [p[0] - pivot[0], p[1] - pivot[1]];
                    let along = rel[0] * d[0] + rel[1] * d[1];
                    let off = [rel[0] - along * d[0], rel[1] - along * d[1]];
                    let far = (off[0] * off[0] + off[1] * off[1]).sqrt();
                    frame[v] = [pivot[0] + along * d[0] + off[0] * turn.cos(), pivot[1] + along * d[1] + off[1] * turn.cos(), -far * turn.sin()];
                }
            }
        }
        // a step starts and ends in its flat states exactly
        frames[0] = model.flat(step.from);
        frames[FRAMES] = model.flat(step.to);
        for frame in &frames {
            for p in frame {
                for c in p {
                    out.extend_from_slice(&((c * SCALE).round().clamp(-32767.0, 32767.0) as i16).to_le_bytes());
                }
            }
        }
    }
    // then the seconds each step takes to play, measured on what was just baked
    let pace = origami::play::Scene::new(&out).durations();
    for s in &pace {
        out.extend_from_slice(&(*s as f32).to_le_bytes());
    }
    println!("pace: {}", pace.iter().map(|s| format!("{s:.2}")).collect::<Vec<_>>().join(" "));
    std::fs::write(&path, &out).unwrap();
    println!("{path}: {} bytes, {} steps of {} frames, {} vertices", out.len(), crane.steps.len(), FRAMES, model.paper.len());
}

/// The solver lets a face give a little (it is springs), which reads as the paper going faceted
/// part way through a fold. Each frame is pulled back to pieces of paper: every face is fitted
/// with the rigid motion nearest to where its corners are (Procrustes, against the face as it
/// is on the sheet), and every vertex goes to the mean of where its faces put it; repeated, the
/// faces agree.
fn rigidify(model: &Model, frames: &mut [Vec<[f64; 3]>]) {
    let mut corners: Vec<Vec<usize>> = vec![Vec::new(); model.faces];
    for (ti, t) in model.tris.iter().enumerate() {
        let f = &mut corners[model.tri_face[ti] as usize];
        for &v in t {
            if !f.contains(&(v as usize)) {
                f.push(v as usize);
            }
        }
    }
    let n = frames.len();
    // (each frame starts from the last one fitted, moved as the solver moved it, so a face that
    // is nearly edge-on cannot settle one way in a frame and the other way in the next)
    let solved = frames.to_vec();
    // A fold made upward never takes paper below the table, but the solver lets a flap sag a
    // little through the layers it lands on (the petal folds: a tenth of the sheet), which shows
    // as the layer under it poking through. Paper on the side a step barely goes to is held to
    // the plane.
    let (lo, hi) = solved.iter().flatten().fold((0.0f64, 0.0f64), |(lo, hi), p| (lo.min(p[2]), hi.max(p[2])));
    let side = if -lo < 0.15 * hi { 1.0 } else if hi < 0.15 * -lo { -1.0 } else { 0.0 };
    let iters = 5000;
    for k in 1..n - 1 {
        let mut x: Vec<[f64; 3]> = (0..solved[k].len()).map(|v| std::array::from_fn(|c| frames[k - 1][v][c] + solved[k][v][c] - solved[k - 1][v][c])).collect();
        fit(model, &corners, &mut x, iters, side);
        frames[k] = x;
    }
    // the chain drifts a little from where the step ends: spread that back over the frames, and fit again
    let last = n - 1;
    let miss: Vec<[f64; 3]> = (0..solved[last].len()).map(|v| std::array::from_fn(|c| frames[last - 1][v][c] + solved[last][v][c] - solved[last - 1][v][c] - solved[last][v][c])).collect();
    for k in 1..last {
        let w = k as f64 / last as f64;
        let mut x: Vec<[f64; 3]> = (0..miss.len()).map(|v| std::array::from_fn(|c| frames[k][v][c] - miss[v][c] * w)).collect();
        fit(model, &corners, &mut x, iters / 5, side);
        frames[k] = x;
    }
}

/// The worst relative change of a paper edge's length over the frames.
fn strain(model: &Model, frames: &[Vec<[f64; 3]>]) -> f64 {
    let mut worst = 0.0f64;
    for frame in frames {
        for &(a, b, rest) in &model.edges {
            let (p, q) = (frame[a as usize], frame[b as usize]);
            let l = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
            worst = worst.max((l - rest).abs() / rest.max(1e-9));
        }
    }
    worst
}

/// Pulls `x` toward pieces of paper: `iters` rounds of fitting each face and averaging,
/// keeping it on the `side` of the plane the step folds to (0: either).
fn fit(model: &Model, corners: &[Vec<usize>], x: &mut [[f64; 3]], iters: usize, side: f64) {
    for _ in 0..iters {
        let mut sum = vec![[0.0f64; 3]; x.len()];
        let mut count = vec![0.0f64; x.len()];
        for f in corners {
            let k = f.len() as f64;
            let (mut cx, mut cr) = ([0.0; 3], [0.0; 2]);
            for &v in f {
                for c in 0..3 { cx[c] += x[v][c] / k; }
                for c in 0..2 { cr[c] += model.paper[v][c] / k; }
            }
            // A (3x2) = sum (x - cx)(r - cr)^T; the nearest rigid map is Q = A (A^T A)^-1/2
            let mut a = [[0.0f64; 2]; 3];
            for &v in f {
                let r = [model.paper[v][0] - cr[0], model.paper[v][1] - cr[1]];
                for c in 0..3 {
                    for d in 0..2 { a[c][d] += (x[v][c] - cx[c]) * r[d]; }
                }
            }
            let m00 = a[0][0] * a[0][0] + a[1][0] * a[1][0] + a[2][0] * a[2][0];
            let m01 = a[0][0] * a[0][1] + a[1][0] * a[1][1] + a[2][0] * a[2][1];
            let m11 = a[0][1] * a[0][1] + a[1][1] * a[1][1] + a[2][1] * a[2][1];
            let det = m00 * m11 - m01 * m01;
            if det <= 1e-24 * (m00 + m11).powi(2) {
                continue;
            }
            // sqrt(M) = (M + sqrt(det) I) / sqrt(tr + 2 sqrt(det)), then its inverse
            let sd = det.sqrt();
            let tt = (m00 + m11 + 2.0 * sd).sqrt();
            let (s00, s01, s11) = ((m00 + sd) / tt, m01 / tt, (m11 + sd) / tt);
            let sdet = s00 * s11 - s01 * s01;
            let (i00, i01, i11) = (s11 / sdet, -s01 / sdet, s00 / sdet);
            let q: [[f64; 2]; 3] = std::array::from_fn(|c| [a[c][0] * i00 + a[c][1] * i01, a[c][0] * i01 + a[c][1] * i11]);
            for &v in f {
                let r = [model.paper[v][0] - cr[0], model.paper[v][1] - cr[1]];
                for c in 0..3 { sum[v][c] += cx[c] + q[c][0] * r[0] + q[c][1] * r[1]; }
                count[v] += 1.0;
            }
        }
        for v in 0..x.len() {
            if count[v] > 0.0 {
                for c in 0..3 { x[v][c] = sum[v][c] / count[v]; }
            }
            if side != 0.0 {
                x[v][2] = side * (side * x[v][2]).max(0.0);
            }
        }
    }
}
