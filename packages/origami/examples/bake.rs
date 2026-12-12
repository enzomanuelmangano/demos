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
        // An inside reverse fold, as stiff paper makes it. The point is two leaves joined along
        // its spine, and the fold is a vertex of four creases on that spine: the spine below
        // the fold, the spine above it (which turns the other way) and the fold's crease on
        // each leaf. Folded flat at both ends, it has one way between them:
        // 1. the two leaves open about the spine, like a book, until they are one flat sheet;
        // 2. the point's spine swings over, in the plane the model lies in, from where it
        //    pointed to where it will point, and as it goes the leaves close again behind it,
        //    with the point between them. For the spine swung by psi, the leaves stand open by
        //    alpha with cos alpha = tan(psi / 2) / tan(beta), beta the angle from the spine
        //    to the crease.
        // The leaves are whole halves of the model: everything on the point's side of the
        // spine, the front half one way and the back half the other (every crease that joins
        // them lies on the spine, so nothing tears). The head is the one exception: the neck
        // it is folded on runs into the body, so only its far end opens, and it twists a
        // little along its length.
        // Solved by the springs instead, the layers cut through each other on the way.
        if let Guess::Reverse { pivot, from, to, front } = step.guess {
            let unit2 = |v: [f64; 2]| { let l = (v[0] * v[0] + v[1] * v[1]).sqrt(); [v[0] / l, v[1] / l] };
            let (f, t) = (unit2(from), unit2(to));
            let d0 = unit2([f[0] + t[0], f[1] + t[1]]);
            let beta = (f[0] * d0[0] + f[1] * d0[1]).clamp(-1.0, 1.0).acos();
            // across the spine, toward the point's side
            let side = (f[0] * d0[1] - f[1] * d0[0]).signum();
            let n = [-f[1] * side, f[0] * side];
            let (dn, df) = (d0[0] * n[0] + d0[1] * n[1], d0[0] * f[0] + d0[1] * f[1]);
            let (start, end) = (model.flat(step.from), model.flat(step.to));
            let head = step.name.contains("head");
            // each vertex: whether a face of the front half has it, and (for the head) of the neck
            let (mut in_front, mut in_neck) = (vec![false; start.len()], vec![false; start.len()]);
            for (ti, tri) in model.tris.iter().enumerate() {
                let tags = model.tags[model.tri_face[ti] as usize];
                for &v in tri {
                    in_front[v as usize] |= tags & front != 0;
                    in_neck[v as usize] |= tags & origami::crane::NECK != 0;
                }
            }
            let opens = (FRAMES as f64 * 0.38).round();
            for (k, frame) in frames.iter_mut().enumerate() {
                // (linear in each part: the demo eases the step as it plays it)
                let k = k as f64;
                let (alpha, psi) = if k <= opens {
                    (std::f64::consts::FRAC_PI_2 * k / opens, 0.0)
                } else {
                    // (the leaves close evenly, and the swing follows from them: the point
                    // goes most of its way at once, then the model closes on it)
                    let u = (k - opens) / (FRAMES as f64 - opens);
                    let alpha = std::f64::consts::FRAC_PI_2 * (1.0 - u);
                    (alpha, 2.0 * (alpha.cos() * beta.tan()).atan())
                };
                for v in 0..start.len() {
                    let (p, q) = (start[v], end[v]);
                    let rel = [p[0] - pivot[0], p[1] - pivot[1]];
                    let (along, across) = (rel[0] * f[0] + rel[1] * f[1], rel[0] * n[0] + rel[1] * n[1]);
                    let up = if in_front[v] { 1.0 } else { -1.0 };
                    frame[v] = p;
                    if ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() >= 1e-9 {
                        // the point: so far along its spine and so far along the crease
                        let c = across / dn;
                        let a = along - c * df;
                        let s = [f[0] * psi.cos() + n[0] * psi.sin(), f[1] * psi.cos() + n[1] * psi.sin()];
                        let d = [f[0] * df + n[0] * dn * alpha.cos(), f[1] * df + n[1] * dn * alpha.cos()];
                        frame[v] = [pivot[0] + a * s[0] + c * d[0], pivot[1] + a * s[1] + c * d[1], up * c * dn * alpha.sin()];
                    } else if across > 1e-9 && (!head || in_neck[v]) {
                        // a leaf: turned about the spine
                        let open = alpha * if head { ((along + 0.6) / 0.45).clamp(0.0, 1.0) } else { 1.0 };
                        frame[v] = [pivot[0] + along * f[0] + across * open.cos() * n[0], pivot[1] + along * f[1] + across * open.cos() * n[1], up * across * open.sin()];
                    }
                }
            }
        }
        // The collapse, as the sheet makes it in the hand: evenly. Solved with one quarter held
        // flat on the table, the other three rise over it and close like the sides of a box, a
        // form of right angles that reads as a drawing of stacked cubes. Its four creases cross
        // at the centre and cut the sheet in eight; there is one motion that treats all eight
        // alike, and it is made here exactly:
        // 1. the centre stays up and the four corners come down and together under it, the
        //    middles of the edges following half as far: a four-pointed star closing;
        // 2. the star's four arms (each two layers, hinged on the line the corners closed
        //    along) close in pairs, left and right, into the flat square, as the square is
        //    laid down on the table.
        // A point of the sheet lies between a crease to a corner and a crease to the middle of
        // an edge, so far along each: it stays so far along each, wherever the two are.
        if step.name.starts_with("collapse") {
            use std::f64::consts::{FRAC_1_SQRT_2, FRAC_PI_2, FRAC_PI_4, PI};
            let n = frames.len() - 1;
            let paper: Vec<[f64; 2]> = model.paper.clone();
            for (k, frame) in frames.iter_mut().enumerate() {
                let u = k as f64 / n as f64;
                let (closing, flattening) = ((u / 0.62).min(1.0), ((u - 0.62) / 0.38).clamp(0.0, 1.0));
                // how far the creases to the corners, and those to the edges, stand from the line they close along
                let corner = FRAC_PI_2 * (1.0 - closing);
                let (a, b) = (corner.cos(), FRAC_1_SQRT_2 * corner.sin());
                let edge = b.atan2(a) + (FRAC_1_SQRT_2 / (a * a + b * b).sqrt()).min(1.0).acos();
                // (the corners go down: the line is the downward one)
                let ray = |polar: f64, around: f64| [polar.sin() * around.cos(), polar.sin() * around.sin(), -polar.cos()];
                // laid down: turned about the line across the sheet until the corners point toward the reader
                let lay = -FRAC_PI_2 * flattening;
                for (v, p) in paper.iter().enumerate() {
                    let angle = p[1].atan2(p[0]).rem_euclid(2.0 * PI);
                    let sector = ((angle / FRAC_PI_4).floor() as usize).min(7);
                    // the sector's two creases: one to a corner (a multiple of 90 degrees), one to an edge
                    let (c, m) = if sector % 2 == 0 { (sector, sector + 1) } else { (sector + 1, sector) };
                    let (ca, ma) = (c as f64 * FRAC_PI_4, m as f64 * FRAC_PI_4);
                    let (c0, m0) = ([ca.cos(), ca.sin()], [ma.cos(), ma.sin()]);
                    // so far along each (the two are 45 degrees apart on the sheet)
                    let det = c0[0] * m0[1] - c0[1] * m0[0];
                    let (along_c, along_m) = ((p[0] * m0[1] - p[1] * m0[0]) / det, (c0[0] * p[1] - c0[1] * p[0]) / det);
                    // the star's arms close toward the nearer of left and right
                    let home = if ma.cos() > 0.0 { if ma.sin() > 0.0 { 0.0 } else { 2.0 * PI } } else { PI };
                    let around = ma + (home - ma) * flattening;
                    let (cr, mr) = (ray(corner, ca), ray(edge, around));
                    let q: [f64; 3] = std::array::from_fn(|i| along_c * cr[i] + along_m * mr[i]);
                    frame[v] = [q[0], q[1] * lay.cos() - q[2] * lay.sin(), q[1] * lay.sin() + q[2] * lay.cos()];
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
