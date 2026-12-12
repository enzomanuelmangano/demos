//! How far the paper that a step leaves where it is strays during the step, in the bake.
//!
//!   cargo run -p origami --release --example still -- gpu/src/origami_crane.bake
use origami::play::Scene;

fn main() {
    let bake = std::fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let scene = Scene::new(&bake);
    let m = &scene.model;
    for (si, st) in scene.crane.steps.iter().enumerate() {
        let mut stays = vec![false; m.paper.len()];
        for (t, &f) in m.tris.iter().zip(&m.tri_face) {
            if m.iso[st.from][f as usize].near(&m.iso[st.to][f as usize]) {
                t.iter().for_each(|&v| stays[v as usize] = true);
            }
        }
        let frames = &scene.baked[si];
        let mut worst = (0.0f32, 0, 0);
        for (fi, frame) in frames.iter().enumerate() {
            for v in (0..m.paper.len()).filter(|&v| stays[v]) {
                let d = (0..3).map(|k| (frame[v][k] - frames[0][v][k]).powi(2)).sum::<f32>().sqrt();
                if d > worst.0 {
                    worst = (d, fi, v);
                }
            }
        }
        println!("{:>2} {:<30} still vertices {:>3} of {}: strays {:.4} (frame {}, vertex {})", si + 1, st.name, stays.iter().filter(|s| **s).count(), m.paper.len(), worst.0, worst.1, worst.2);
    }
}
