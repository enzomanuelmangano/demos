//! Which paper moves in a step: for each vertex that moves, how far and the tags of its faces.
//! `cargo run -p origami --release --example movers -- <bake> <step name part>`
use origami::crane::{HEAD, NECK, PETAL_B, PETAL_F, TAIL};
fn main() {
    let mut args = std::env::args().skip(1);
    let bake = std::fs::read(args.next().expect("movers <bake> <name>")).unwrap();
    let want = args.next().unwrap_or_default();
    let s = origami::play::Scene::new(&bake);
    for (i, frames) in s.baked.iter().enumerate() {
        if !s.crane.steps[i].name.contains(&want) { continue; }
        let mut tags = vec![0u32; s.model.paper.len()];
        for (t, tri) in s.model.tris.iter().enumerate() { for &v in tri { tags[v as usize] |= s.model.tags[s.model.tri_face[t] as usize]; } }
        // whether every face a vertex is in is a petal flap's
        let mut only = vec![true; s.model.paper.len()];
        for (t, tri) in s.model.tris.iter().enumerate() { for &v in tri { only[v as usize] &= s.model.tags[s.model.tri_face[t] as usize] & (PETAL_F | PETAL_B) != 0; } }
        let (mut neck, mut tail, mut head, mut other) = (0, 0, 0, 0);
        for v in 0..s.model.paper.len() {
            let far = frames.iter().map(|f| { let (p, q) = (f[v], frames[0][v]); ((p[0]-q[0]).powi(2)+(p[1]-q[1]).powi(2)+(p[2]-q[2]).powi(2)).sqrt() }).fold(0.0f32, f32::max);
            if far > 2e-3 {
                if tags[v] & HEAD != 0 { head += 1 } else if tags[v] & NECK != 0 { neck += 1 } else if tags[v] & TAIL != 0 { tail += 1 } else { other += 1 }
                println!("  v{v:<3} moves {far:.3}  start ({:.2},{:.2})  neck {} tail {} head {} petal {} all-petal {}", frames[0][v][0], frames[0][v][1], tags[v] & NECK != 0, tags[v] & TAIL != 0, tags[v] & HEAD != 0, tags[v] & (PETAL_F | PETAL_B) != 0, only[v]);
            }
        }
        println!("{}: moving vertices: head {head}, neck {neck}, tail {tail}, other {other}", s.crane.steps[i].name);
    }
}
