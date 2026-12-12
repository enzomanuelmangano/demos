//! Contact sheets of the crane: `cargo run -p origami --release --example sheet -- <dir> [flat|fold]`.
use origami::crane::{crane, Shape};
use origami::debug::{Camera, Canvas};
use origami::mesh::Model;
use origami::sim::{Fold, Params, Solver};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let dir = args.get(1).cloned().unwrap_or_else(|| "/tmp/origami".into());
    let mode = args.get(2).cloned().unwrap_or_else(|| "flat".into());
    std::fs::create_dir_all(&dir).unwrap();
    let c = crane(Shape::default());
    let m = Model::build(&c.sheet);
    eprintln!("{} faces, {} vertices, {} triangles, {} hinges, {} states", m.faces, m.paper.len(), m.tris.len(), m.hinges.len(), m.states);
    let t = 300;
    if mode == "flat" {
        // every state from above, layers spread, front and back
        let cols = m.states;
        let mut cv = Canvas::new(cols * t, 2 * t);
        for s in 0..m.states {
            let flip: Vec<bool> = m.iso[s].iter().map(|i| i.flipped()).collect();
            let x = m.flat(s);
            for (row, pitch) in [(0usize, 62.0), (1, -62.0)] {
                let cam = Camera::orbit([0.0, -0.3, 0.0], 18.0, pitch, 2.4);
                cv.draw(&m, &x, &cam, (s * t, row * t, t, t), Some((&m.rank[s], &flip, 0.012)));
            }
        }
        std::fs::write(format!("{dir}/flat.png"), cv.png()).unwrap();
        return;
    }
    let only: Option<usize> = args.get(3).and_then(|v| v.parse().ok());
    let frames = 8;
    let rows: Vec<usize> = (0..c.steps.len()).filter(|i| only.map_or(true, |o| o == *i)).collect();
    let raw = mode == "guess";
    let mut cv = Canvas::new((frames + 1) * t, rows.len() * t);
    for (row, &si) in rows.iter().enumerate() {
        let step = &c.steps[si];
        let fold = Fold::new(&m, step.from, step.to, step.guess);
        let mut solver = Solver::new(&m, step.from, Params::default());
        let start = std::time::Instant::now();
        let flip_a: Vec<bool> = m.iso[step.from].iter().map(|i| i.flipped()).collect();
        let flip_b: Vec<bool> = m.iso[step.to].iter().map(|i| i.flipped()).collect();
        let (mut worst_stretch, mut worst_bend): (f64, f64) = (0.0, 0.0);
        let mut draw = |f: usize, x: &[[f64; 3]]| {
            let cam = Camera::orbit([0.0, -0.3, 0.3], 24.0, 38.0, 2.6);
            let (rank, flip) = if f * 2 < frames { (&m.rank[step.from], &flip_a) } else { (&m.rank[step.to], &flip_b) };
            cv.draw(&m, x, &cam, (f * t, row * t, t, t), Some((rank, flip, 0.004)));
        };
        if raw {
            for f in 0..=frames {
                draw(f, &fold.at(f as f64 / frames as f64));
            }
        } else {
            solver.run(&fold, frames, |f, x| draw(f, x));
        }
        let _ = (&mut worst_stretch, &mut worst_bend);
        let (stretch, bend) = solver.error(&fold.flat);
        let end = m.flat(step.to);
        let off = solver.x.iter().zip(&end).map(|(a, b)| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()).fold(0.0, f64::max);
        let tear = (1..8).map(|i| fold.tear(i as f64 / 8.0)).fold(0.0, f64::max);
        eprintln!("{si:2} {:32} guess tears {tear:.3}  end: stretch {stretch:.5} bend {bend:.3} rad, {off:.4} from flat  {:?}", step.name, start.elapsed());
    }
    std::fs::write(format!("{dir}/fold.png"), cv.png()).unwrap();
}
