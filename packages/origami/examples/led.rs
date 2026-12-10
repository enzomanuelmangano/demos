//! Folds the whole crane on the simulated sheet led by the solved fold (`origami::live::Led`),
//! printing what the meter reads through each step and writing a contact sheet.
//!
//!   cargo run -p origami --release --example led -- <bake> <out.png> [edge size]
//!
//! FROM=n and TO=n draw only those steps, larger.
use origami::debug::{Camera, Canvas};
use origami::live::Led;
use origami::paper::Params;

fn main() {
    let mut args = std::env::args().skip(1);
    let bake = std::fs::read(args.next().expect("led <bake> <out.png> [edge size]")).unwrap();
    let out = args.next().expect("led <bake> <out.png> [edge size]");
    let size: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(0.16);
    let knob = |k: &str, d: f64| std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d);
    let base = Params::default();
    let mut led = Led::new(&bake, size, Params { thickness: knob("THICK", base.thickness), rub: knob("RUB", base.rub), substeps: knob("SUB", base.substeps as f64) as usize, ..base });
    led.paper.guide = knob("GUIDE", led.paper.guide);
    let steps = led.scene.crane.steps.len();
    println!("{} vertices, {} triangles", led.paper.x.len(), led.paper.tris.len());
    let env = |k: &str, d: usize| std::env::var(k).ok().and_then(|s| s.parse().ok()).unwrap_or(d);
    let (first, last) = (env("FROM", 1) - 1, env("TO", steps).min(steps));
    let (cols, tile) = if last - first < steps { (8usize, 300usize) } else { (8usize, 200usize) };
    let mut canvas = Canvas::new(cols * tile, (last - first) * tile);
    let dt = 1.0 / 60.0;
    let began = std::time::Instant::now();
    let mut frames = 0;
    for si in 0..last {
        // the step, then a rest of half a second (the last step ends half way: the crane done)
        let span = if si + 1 == steps { 0.5 } else { 1.0 };
        let total = ((led.scene.pace.get(si).copied().unwrap_or(1.2) + 0.5) / dt) as usize;
        let moving = total - (0.5 / dt) as usize;
        let (mut stretch, mut through, mut pressed, mut off, mut speed) = (0.0f64, 0usize, 0usize, 0.0f64, 0.0f64);
        let mut shown = 0;
        for frame in 1..=total {
            let at = si as f64 + span * (frame as f64 / moving as f64).min(1.0);
            led.follow(at, dt);
            frames += 1;
            let m = led.read();
            if env("WATCH", 0) == si + 1 && m.through > 0 && shown < 2 {
                shown += 1;
                println!("  frame {frame} of {moving}: through {}", m.through);
                for line in led.wrong(led.scene.crane.steps[si].to, 10) {
                    println!("  {line}");
                }
            }
            (stretch, through, pressed, off) = (stretch.max(m.stretch), through.max(m.through), pressed.max(m.pressed), off.max(m.off));
            speed = m.speed;
            let shot = frame * cols / total;
            if si >= first && shot > (frame - 1) * cols / total {
                let cam = Camera::orbit([0.0, 0.0, 0.3], 20.0, 38.0, 2.6);
                canvas.mesh(&led.paper.x, &led.paper.tris, &cam, ((shot - 1) * tile, (si - first) * tile, tile, tile));
            }
        }
        if env("WATCH", 0) == si + 1 {
            for line in led.wrong(led.scene.crane.steps[si].to, 40) {
                println!("  {line}");
            }
        }
        let m = led.read();
        println!("{:>2} {:<30} worst: stretch {:.2}% through {through} pressed {pressed} off {off:.3} | at rest: stretch {:.2}% through {} pressed {} of {} off {:.3} speed {speed:.3} height {:.1}", si + 1, led.scene.crane.steps[si].name, stretch * 100.0, m.stretch * 100.0, m.through, m.pressed, m.contacts, m.off, m.height);
    }
    let took = began.elapsed().as_secs_f64();
    println!("{frames} frames in {took:.2} s: {:.2} ms a frame", took * 1000.0 / frames as f64);
    std::fs::write(&out, canvas.png()).unwrap();
}
