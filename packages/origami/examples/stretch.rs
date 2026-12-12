//! How much the baked paper stretches in each step: the worst change of a paper edge's length
//! over the step's frames. `cargo run -p origami --release --example stretch -- <bake>`
fn main() {
    let bake = std::fs::read(std::env::args().nth(1).expect("stretch <bake>")).unwrap();
    let s = origami::play::Scene::new(&bake);
    for (i, frames) in s.baked.iter().enumerate() {
        let (mut worst, mut at) = (0.0f64, 0);
        for (k, frame) in frames.iter().enumerate() {
            for &(a, b, rest) in &s.model.edges {
                let (p, q) = (frame[a as usize], frame[b as usize]);
                let l = f64::from(((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt());
                let e = (l - rest).abs() / rest.max(1e-9);
                if e > worst { (worst, at) = (e, k); }
            }
        }
        println!("{:>2} {:<32} stretch {:.4} (frame {at})", i + 1, s.crane.steps[i].name, worst);
    }
}
