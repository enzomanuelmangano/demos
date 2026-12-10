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
        // A reverse fold is played as the point turning over its crease in one piece, the rest
        // still: the one rigid motion that keeps the crease where it is, so no face is ever
        // stretched or squeezed flat on the way (a swing in the plane collapses the point's faces
        // half way, and their layers jump). Solved, the whole model opens like a book to let the
        // point through, which is what paper does and reads as crumpling.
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
                    frame[v] = [pivot[0] + along * d[0] + off[0] * turn.cos(), pivot[1] + along * d[1] + off[1] * turn.cos(), far * turn.sin()];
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
