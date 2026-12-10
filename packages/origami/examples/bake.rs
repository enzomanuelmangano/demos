//! Solves every step of the crane and writes the paper's motion as one file, for the demo to
//! play (gpu/src/origami_crane.rs): solving takes a tenth of a second a step, too long for a frame.
//!
//!   cargo run -p origami --release --example bake -- gpu/src/origami_crane.bake
//!
//! Layout, little endian: "ORIG", u32 vertices, u32 steps, u32 frames a step, u32 a check of
//! the mesh (`origami::crane::check`); then for each step, each of its frames + 1 samples,
//! each vertex: x, y, z as i16, in units of 1 / SCALE.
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
        // A reverse fold is played as the point swinging round its pivot in the plane of the
        // model, its two halves parting like a beak as it goes and closing as it lands. Solved,
        // the whole model opens like a book to let the point through, which is what paper does
        // and reads as crumpling; turned out of the plane in one piece, the point stands straight
        // up half way. Each vertex keeps its distance to the pivot and turns by its own angle to
        // where the fold puts it, all the same way round, the short way the point goes.
        if let Guess::Reverse { pivot, from, to, front } = step.guess {
            let (start, end) = (model.flat(step.from), model.flat(step.to));
            let angle = |v: [f64; 2]| v[1].atan2(v[0]);
            let tau = std::f64::consts::TAU;
            let wrap = |a: f64, near: f64| a + tau * ((near - a) / tau).round();
            let swing = wrap(angle(to) - angle(from), 0.0);
            // the crease the point turns over: the line through the pivot half way between from and to
            let d = { let v = [from[0] + to[0], from[1] + to[1]]; let l = (v[0] * v[0] + v[1] * v[1]).sqrt(); [v[0] / l, v[1] / l] };
            // which half of the point a vertex is in: +1 front, -1 back, 0 on the fold that joins them
            let mut half = vec![0i32; model.paper.len()];
            let mut seen = vec![(false, false); model.paper.len()];
            for (t, tri) in model.tris.iter().enumerate() {
                let f = model.tags[model.tri_face[t] as usize] & front != 0;
                for &v in tri {
                    let e = &mut seen[v as usize];
                    if f { e.0 = true } else { e.1 = true }
                }
            }
            for (v, e) in seen.iter().enumerate() {
                half[v] = match e { (true, false) => 1, (false, true) => -1, _ => 0 };
            }
            for (k, frame) in frames.iter_mut().enumerate() {
                let t = k as f64 / FRAMES as f64;
                for v in 0..start.len() {
                    let (p, q) = (start[v], end[v]);
                    frame[v] = p;
                    if ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt() < 1e-9 {
                        continue;
                    }
                    let (rp, rq) = ([p[0] - pivot[0], p[1] - pivot[1]], [q[0] - pivot[0], q[1] - pivot[1]]);
                    let r = (rp[0] * rp[0] + rp[1] * rp[1]).sqrt();
                    let a0 = angle(rp);
                    let turn = wrap(angle(rq) - a0, swing);
                    // (linear: the demo eases the step as it plays it)
                    let a = a0 + turn * t;
                    // off the crease, the halves part, most half way
                    let off = (rp[0] * d[1] - rp[1] * d[0]).abs();
                    let open = f64::from(half[v]) * 0.22 * off * (std::f64::consts::PI * t).sin();
                    frame[v] = [pivot[0] + r * a.cos(), pivot[1] + r * a.sin(), open];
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
    std::fs::write(&path, &out).unwrap();
    println!("{path}: {} bytes, {} steps of {} frames, {} vertices", out.len(), crane.steps.len(), FRAMES, model.paper.len());
}
