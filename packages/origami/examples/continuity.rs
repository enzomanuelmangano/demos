//! Plays the baked crane in fine steps and reports where the drawn paper jumps: the largest
//! move of any triangle corner from one sample to the next, against the typical move there.
//!
//!   cargo run -p origami --release --example continuity -- gpu/src/origami_crane.bake [from] [to]
use origami::play::Scene;

const STRIDE: usize = 18;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bake = std::fs::read(&a[1]).unwrap();
    let (from, to): (f64, f64) = (a.get(2).map_or(0.0, |s| s.parse().unwrap()), a.get(3).map_or(16.5, |s| s.parse().unwrap()));
    let mut scene = Scene::new(&bake);
    let dt = 0.0005;
    let (mut prev, mut prev_fit): (Vec<f32>, ([f32; 3], f32)) = (Vec::new(), ([0.0; 3], 0.0));
    let mut rows: Vec<(f64, f32, f32, usize, f32)> = Vec::new();
    let n = ((to - from) / dt).round() as usize;
    for i in 0..=n {
        let at = from + i as f64 * dt;
        let mut out = Vec::new();
        scene.vertices(at, std::env::var("GAP").map_or(0.0035, |g| g.parse().unwrap()), 0.0, &mut out);
        if let Ok(c) = std::env::var("CORNER") {
            let c: usize = c.parse().unwrap();
            let v = &out[c * STRIDE..c * STRIDE + 6];
            println!("{at:.4} pos {:.4} {:.4} {:.4} n {:.3} {:.3} {:.3}", v[0], v[1], v[2], v[3], v[4], v[5]);
        }
        if !prev.is_empty() {
            let m = scene.model.tris.len() * 3;
            let (mut worst, mut wi, mut sum) = (0.0f32, 0, 0.0f32);
            for k in 0..m {
                let (p, q) = (&out[k * STRIDE..k * STRIDE + 3], &prev[k * STRIDE..k * STRIDE + 3]);
                let d = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
                sum += d;
                if d > worst { worst = d; wi = k; }
            }
            let fit = scene.fit;
            let fd = ((fit.0[0] - prev_fit.0[0]).powi(2) + (fit.0[1] - prev_fit.0[1]).powi(2) + (fit.0[2] - prev_fit.0[2]).powi(2)).sqrt() + (fit.1 - prev_fit.1).abs();
            rows.push((at, worst, sum / m as f32, if out.len() != prev.len() { 1 } else { 0 } + wi * 10, fd));
        }
        prev_fit = scene.fit;
        prev = out;
    }
    // a jump: a corner moving far more than it did in the samples around it
    let mut med: Vec<f32> = rows.iter().map(|r| r.1).collect();
    med.sort_by(f32::total_cmp);
    let typical = med[med.len() / 2].max(1e-6);
    if std::env::var("ZMAX").is_ok() { for st in [13usize, 14, 15] { let f = &scene.baked[st][12]; println!("step {st} frame 12 max z {:.4}", f.iter().map(|p| p[2].abs()).fold(0.0f32, f32::max)); } }
    println!("typical worst move per sample {typical:.6}");
    let mut spikes: Vec<&(f64, f32, f32, usize, f32)> = rows.iter().filter(|r| r.1 > 8.0 * typical || r.4 > 0.01).collect();
    spikes.sort_by(|a, b| b.1.total_cmp(&a.1));
    // a jolt: the speed of the fastest corner changing by far more than its own size in a sample
    for w in rows.windows(2) {
        let (a, b) = (w[0].1, w[1].1);
        if b.max(a) > typical && (b > 2.5 * a || a > 2.5 * b) {
            println!("jolt at {:.4}: {:.5} -> {:.5}", w[1].0, a, b);
        }
    }
    for r in spikes.iter().take(40) {
        println!("at {:.4}  worst {:.5}  mean {:.6}  corner {}  count-changed {}  fit {:.5}", r.0, r.1, r.2, r.3 / 10, r.3 % 10, r.4);
    }
}
