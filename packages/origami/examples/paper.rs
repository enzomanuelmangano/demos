//! Folds the crane on the simulated sheet (`origami::paper`), step by step, printing what the
//! meter reads at the end of each and writing a contact sheet of the motion.
//!
//!   cargo run -p origami --release --example paper -- <out.png> [last step] [edge size]
use origami::crane::{crane, Shape};
use origami::debug::{Camera, Canvas};
use origami::mesh::Model;
use origami::paper::{Meter, Paper, Params};

fn main() {
    let mut args = std::env::args().skip(1);
    let out = args.next().expect("paper <out.png> [last step] [edge size]");
    let last: usize = args.next().and_then(|s| s.parse().ok()).unwrap_or(8);
    let size: f64 = args.next().and_then(|s| s.parse().ok()).unwrap_or(0.16);
    let crane = crane(Shape::default());
    let model = Model::build(&crane.sheet);
    let mut paper = Paper::new(&model, size, Params::default());
    println!("{} vertices, {} triangles, {} edges, {} bends", paper.x.len(), paper.tris.len(), paper.edges.len(), paper.bends.len());
    let steps = &crane.steps[..last.min(crane.steps.len())];
    let (cols, tile) = (6usize, 220usize);
    let first: usize = std::env::var("FROM").ok().and_then(|s| s.parse().ok()).unwrap_or(1) - 1;
    let (cols, tile) = if first > 0 { (8usize, 300usize) } else { (cols, tile) };
    let mut canvas = Canvas::new(cols * tile, (steps.len() - first) * tile);
    let (dt, fold, settle) = (1.0 / 60.0, 1.6, 0.6);
    let mut turned = false;
    let began = std::time::Instant::now();
    let mut frames = 0;
    for (si, step) in steps.iter().enumerate() {
        if step.back != turned {
            paper.turn_over();
            turned = step.back;
        }
        // one hand holds the paper that stays where it is in both states
        let stays: Vec<bool> = (0..model.faces).map(|f| model.iso[step.from][f].near(&model.iso[step.to][f])).collect();
        let held: Vec<bool> = paper.vert_face.iter().map(|&f| stays[f as usize]).collect();
        // (a vertex on a crease belongs to the paper that stays if any of its faces does)
        let mut on: Vec<bool> = held.clone();
        for (t, &f) in paper.tris.iter().zip(&paper.tri_face) {
            if stays[f as usize] {
                for &v in t {
                    on[v as usize] = true;
                }
            }
        }
        paper.crease(&model, step.to);
        paper.hold(|v| on[v]);
        let total = ((fold + settle) / dt) as usize;
        let mut frame = 0;
        // (the step is over when the fold is made and the paper has come to rest)
        while frame < total || (Meter::read(&paper).speed > 0.02 && frame < total * 3) {
            let s = ((frame as f64 * dt) / fold).min(1.0);
            paper.aim(&model, step.from, step.to, s * s * (3.0 - 2.0 * s));
            if Meter::read(&paper).stretch > 0.5 {
                break;
            }
            paper.step(dt);
            frames += 1;
            if std::env::var("WATCH").ok().and_then(|w| w.parse::<usize>().ok()) == Some(si + 1) && frame % 12 == 0 {
                // the creases that are moving: where they aim, where they are
                let moving: Vec<&origami::paper::Bend> = paper.bends.iter().filter(|b| b.made && model.angle(step.from, &b.h) != model.angle(step.to, &b.h)).collect();
                let still: Vec<&origami::paper::Bend> = paper.bends.iter().filter(|b| b.made && model.angle(step.from, &b.h) == model.angle(step.to, &b.h)).collect();
                let mean = |bs: &[&origami::paper::Bend]| bs.iter().map(|b| origami::sim::dihedral(&paper.x, &b.h).0).sum::<f64>() / bs.len().max(1) as f64;
                let aim = moving.iter().map(|b| b.aim).sum::<f64>() / moving.len().max(1) as f64;
                let m = Meter::read(&paper);
                println!("  f{frame:<3} aim {aim:+.2} moving {:+.2} ({}) still {:+.2} ({})  held {}  pieces {}  {}", mean(&moving), moving.len(), mean(&still), still.len(), paper.held.iter().flatten().count(), paper.faces.len(), m);
            }
            frame += 1;
            let shot = frame * cols / total;
            if si >= first && shot <= cols && shot > (frame - 1) * cols / total {
                let cam = Camera::orbit([0.0, 0.0, 0.3], if turned { 160.0 } else { 20.0 }, 38.0, if first > 0 { 2.0 } else { 2.6 });
                let view: Vec<[f64; 3]> = paper.x.clone();
                canvas.mesh(&view, &paper.tris, &cam, ((shot - 1) * tile, (si - first) * tile, tile, tile));
            }
        }
        let read = Meter::against(&paper, &model, step.to, turned);
        println!("{:>2} {:<30} {:.1} s  {}", si + 1, step.name, frame as f64 * dt, read);
        if read.stretch > 0.5 {
            println!("the sheet is coming apart: stopped");
            break;
        }
    }
    let took = began.elapsed().as_secs_f64();
    println!("{frames} frames in {took:.2} s: {:.2} ms a frame", took * 1000.0 / frames as f64);
    std::fs::write(&out, canvas.png()).unwrap();
}
