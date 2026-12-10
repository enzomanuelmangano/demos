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
use origami::sim::{Fold, Params, Solver};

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
