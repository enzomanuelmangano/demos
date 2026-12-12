//! Prints the crane's acts in order (what the demo's page counts): `cargo run -p origami --example plan -- <bake>`.
fn main() {
    let bake = std::fs::read(std::env::args().nth(1).expect("plan <bake>")).unwrap();
    let s = origami::play::Scene::new(&bake);
    for (i, (from, to, act)) in s.plan().iter().enumerate() {
        let name = match act { origami::play::Act::Turn(k) => format!("turn before {}", s.crane.steps[*k].name), origami::play::Act::Fold(k) => s.crane.steps[*k].name.to_string(), a => format!("{a:?}") };
        println!("{:>2}  {:>6.2} -> {:<6.2} {name}", i + 1, from, to);
    }
}
