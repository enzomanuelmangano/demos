//! Folds the crane on the simulated sheet (`origami::live`), step by step, printing what the
//! meter reads at the end of each and writing a contact sheet of the motion.
//!
//!   cargo run -p origami --release --example paper -- <out.png> [last step] [edge size]
//!
//! FROM=n draws the steps from n on, larger.
use origami::debug::{Camera, Canvas};
use origami::live::Live;
use origami::paper::{Meter, Params};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("paper <out.png> [last step] [edge size]");
    let last: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(9);
    let size: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(0.16);
    let mut live = Live::new(size, Params::default());
    let last = last.min(live.crane.steps.len());
    println!("{} vertices, {} triangles, {} edges, {} bends", live.paper.x.len(), live.paper.tris.len(), live.paper.edges.len(), live.paper.bends.len());
    let first: usize = std::env::var("FROM").ok().and_then(|s| s.parse().ok()).unwrap_or(1) - 1;
    let (cols, tile) = if first > 0 { (8usize, 300usize) } else { (6usize, 220usize) };
    let mut canvas = Canvas::new(cols * tile, (last - first) * tile);
    let (dt, total) = (1.0 / 60.0, 132usize);
    let began = std::time::Instant::now();
    let mut frames = 0;
    for si in 0..last {
        live.begin(si);
        let mut frame = 0;
        loop {
            let over = live.tick(dt);
            frames += 1;
            frame += 1;
            let shot = frame * cols / total;
            if si >= first && shot <= cols && shot > (frame - 1) * cols / total {
                let cam = Camera::orbit([0.0, 0.0, 0.3], if live.turned { 160.0 } else { 20.0 }, 38.0, if first > 0 { 2.0 } else { 2.6 });
                canvas.mesh(&live.paper.x, &live.paper.tris, &cam, ((shot - 1) * tile, (si - first) * tile, tile, tile));
            }
            if over || Meter::read(&live.paper).stretch > 0.5 {
                break;
            }
        }
        let read = live.read();
        println!("{:>2} {:<30} {:.1} s  {}", si + 1, live.crane.steps[si].name, live.time, read);
        if read.stretch > 0.5 {
            println!("the sheet is coming apart: stopped");
            break;
        }
    }
    let took = began.elapsed().as_secs_f64();
    println!("{frames} frames in {took:.2} s: {:.2} ms a frame", took * 1000.0 / frames as f64);
    std::fs::write(&out, canvas.png()).unwrap();
}
