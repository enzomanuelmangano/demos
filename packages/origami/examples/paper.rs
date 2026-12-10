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
    let mut params = Params::default();
    if let Some(f) = std::env::var("FLAT").ok().and_then(|e| e.parse().ok()) {
        params.flat = f;
    }
    if let Some(f) = std::env::var("GRIP").ok().and_then(|e| e.parse().ok()) {
        params.grip = f;
    }
    if let Some(f) = std::env::var("DAMP").ok().and_then(|e| e.parse().ok()) {
        params.damping = f;
    }
    let mut paper = Paper::new(&model, size, params);
    println!("{} vertices, {} triangles, {} edges, {} bends", paper.x.len(), paper.tris.len(), paper.edges.len(), paper.bends.len());
    let steps = &crane.steps[..last.min(crane.steps.len())];
    let (cols, tile) = (6usize, 220usize);
    let first: usize = std::env::var("FROM").ok().and_then(|s| s.parse().ok()).unwrap_or(1) - 1;
    let (cols, tile) = if first > 0 { (8usize, 300usize) } else { (cols, tile) };
    let mut canvas = Canvas::new(cols * tile, (steps.len() - first) * tile);
    let (dt, fold, settle) = (1.0 / 60.0, std::env::var("FOLD").ok().and_then(|e| e.parse().ok()).unwrap_or(1.6), 0.6);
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
        // (it holds away from the fold: paper next to what moves is left to settle as it must)
        let margin: f64 = std::env::var("MARGIN").ok().and_then(|e| e.parse().ok()).unwrap_or(0.0);
        let free: Vec<[f64; 3]> = (0..paper.x.len()).filter(|&v| !on[v]).map(|v| paper.x[v]).collect();
        let on: Vec<bool> = (0..paper.x.len()).map(|v| on[v] && free.iter().all(|f| (f[0] - paper.x[v][0]).powi(2) + (f[1] - paper.x[v][1]).powi(2) + (f[2] - paper.x[v][2]).powi(2) > margin * margin)).collect();
        paper.hold(|v| on[v]);
        // the other hand: when the paper that turns over all turns over one line, it takes the
        // part furthest from that line and carries it over, on a half circle about the line
        let flip = if turned { -1.0 } else { 1.0 };
        let mut lines: Vec<([f64; 2], [f64; 2], f64)> = Vec::new();
        let mut turning = vec![false; model.faces];
        let mut line_of: Vec<Option<usize>> = vec![None; model.faces];
        for f in 0..model.faces {
            let (a, b) = (&model.iso[step.from][f], &model.iso[step.to][f]);
            if a.flipped() == b.flipped() {
                continue;
            }
            turning[f] = true;
            let d = |r: [f64; 2]| { let (p, q) = (a.apply(r), b.apply(r)); (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) };
            let far = paper.tris.iter().zip(&paper.tri_face).filter(|(_, &g)| g as usize == f).flat_map(|(t, _)| t.iter().map(|&v| paper.rest[v as usize])).fold(None, |best: Option<[f64; 2]>, r| match best {
                Some(b) if d(b) >= d(r) => Some(b),
                _ => Some(r),
            });
            let Some(far) = far else { continue };
            let (p, q) = (a.apply(far), b.apply(far));
            let (mid, d) = ([(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0], [q[0] - p[0], q[1] - p[1]]);
            let l = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if l < 1e-6 {
                continue;
            }
            let n = [d[0] / l, d[1] / l];
            // (the same line, whichever way its normal was found to point)
            let n = if n[0] < -1e-9 || (n[0].abs() <= 1e-9 && n[1] < 0.0) { [-n[0], -n[1]] } else { n };
            // (which line each face turns over, and how far the furthest point on it goes)
            match lines.iter_mut().position(|(m, k, _)| (k[0] - n[0]).abs() < 1e-6 && (k[1] - n[1]).abs() < 1e-6 && ((m[0] - mid[0]) * n[0] + (m[1] - mid[1]) * n[1]).abs() < 1e-6) {
                Some(i) => lines[i].2 = lines[i].2.max(l),
                None => lines.push((mid, n, l)),
            }
            line_of[f] = lines.iter().position(|(m, k, _)| (k[0] - n[0]).abs() < 1e-6 && (k[1] - n[1]).abs() < 1e-6 && ((m[0] - mid[0]) * n[0] + (m[1] - mid[1]) * n[1]).abs() < 1e-6);
        }
        println!("   turning faces {}, lines {:.3?}", turning.iter().filter(|t| **t).count(), lines);
        // (several lines: the hand takes the paper that goes furthest, if it goes twice as far as
        // any other, and the rest follows; when nothing leads like that the creases do the work)
        let lead = (0..lines.len()).max_by(|&a, &b| lines[a].2.total_cmp(&lines[b].2));
        let hand = std::env::var("HAND").map(|h| h != "0").unwrap_or(true) && lead.is_some_and(|i| lines.iter().enumerate().all(|(j, l)| j == i || l.2 * 2.0 <= lines[i].2));
        // (vertex, the foot of its half circle, its start from the foot, its radius)
        let mut grabbed: Vec<(usize, [f64; 3], [f64; 3], [f64; 2])> = Vec::new();
        if hand {
            let (mid, n) = (lines[lead.unwrap()].0, lines[lead.unwrap()].1);
            let (mid, n) = ([mid[0] * flip, mid[1]], [n[0] * flip, n[1]]);
            let away = |v: usize| (paper.x[v][0] - mid[0]) * n[0] + (paper.x[v][1] - mid[1]) * n[1];
            let mut of: Vec<usize> = paper.tris.iter().zip(&paper.tri_face).filter(|(_, &g)| line_of[g as usize] == lead).flat_map(|(t, _)| t.iter().map(|&v| v as usize)).filter(|&v| !on[v]).collect();
            of.sort_unstable();
            of.dedup();
            let most = of.iter().map(|&v| away(v).abs()).fold(0.0, f64::max);
            // the line is the hinge: as high as the paper is there
            let at: Vec<f64> = paper.tris.iter().zip(&paper.tri_face).filter(|(_, &g)| line_of[g as usize] == lead).flat_map(|(t, _)| t.iter().map(|&v| v as usize)).filter(|&v| away(v).abs() < 0.05 * most).map(|v| paper.x[v][2]).collect();
            let height = if at.is_empty() { paper.params.thickness / 2.0 } else { at.iter().sum::<f64>() / at.len() as f64 };
            for &v in &of {
                let d = away(v);
                if d.abs() >= 0.8 * most {
                    let x = paper.x[v];
                    // (the foot of its circle on the hinge, the way out from it, its radius and the angle it starts at)
                    let up = x[2] - height;
                    grabbed.push((v, [x[0] - d * n[0], x[1] - d * n[1], height], [d.signum() * n[0], d.signum() * n[1], 0.0], [(d * d + up * up).sqrt(), up.atan2(d.abs())]));
                }
            }
            println!("   a hand carries {} points over one line, such as {:.3?} at {:.3?}", grabbed.len(), paper.rest[grabbed[0].0], paper.x[grabbed[0].0]);
        }
        let total = ((fold + settle) / dt) as usize;
        let mut frame = 0;
        let mut shown = 0;
        // (the step is over when the fold is made and the paper has come to rest)
        while frame < total || (Meter::read(&paper).speed > 0.02 && frame < total * 3) {
            let s = ((frame as f64 * dt) / fold).min(1.0);
            let e = s * s * (3.0 - 2.0 * s);
            paper.aim(&model, step.from, step.to, e);
            if hand {
                // the creases follow the hand; once it has laid the paper down they press it flat
                paper.drive = if s < 1.0 { std::env::var("DRIVE").ok().and_then(|e| e.parse().ok()).unwrap_or(0.1) } else { 1.0 };
                let to: Vec<(usize, [f64; 3])> = if e < 0.94 {
                    grabbed.iter().map(|&(v, foot, out, [r, a0])| {
                        // it comes down on the other side a few sheets up: the paper it lands on
                        let a1 = a0.max((4.0 * paper.params.thickness / r).min(1.0).asin());
                        let a = a0 + (std::f64::consts::PI - a1 - a0) * e;
                        (v, [foot[0] + out[0] * r * a.cos(), foot[1] + out[1] * r * a.cos(), foot[2] + r * a.sin()])
                    }).collect()
                } else {
                    Vec::new()
                };
                paper.carry(&to);
            }
            if Meter::read(&paper).stretch > 0.5 {
                break;
            }
            paper.step(dt);
            frames += 1;
            if std::env::var("WATCH").ok().and_then(|w| w.parse::<usize>().ok()) == Some(si + 1) && shown < 3 {
                let mut any = false;
                for &(v, ti, gap, side) in &paper.near {
                    let q = paper.tris[ti as usize].map(|i| paper.x[i as usize]);
                    let (c, bary) = origami::paper::closest(paper.x[v as usize], q);
                    let u = [paper.x[v as usize][0] - c[0], paper.x[v as usize][1] - c[1], paper.x[v as usize][2] - c[2]];
                    let (e1, e2) = ([q[1][0] - q[0][0], q[1][1] - q[0][1], q[1][2] - q[0][2]], [q[2][0] - q[0][0], q[2][1] - q[0][1], q[2][2] - q[0][2]]);
                    let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                    let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                    let depth = (u[0] * n[0] + u[1] * n[1] + u[2] * n[2]) * side / nl;
                    if side != 0.0 && bary.iter().all(|&b| b > 1e-4) && depth < 0.0 {
                        any = true;
                        println!("  f{frame} through v{v} rest {:.3?} at {:.3?} held {} | tri rest {:.3?} at {:.3?} held {} | depth {depth:.4} gap {gap:.4} side {side}", paper.rest[v as usize], paper.x[v as usize], paper.held[v as usize].is_some(), paper.tris[ti as usize].map(|i| paper.rest[i as usize]), q, paper.held[paper.tris[ti as usize][0] as usize].is_some());
                    }
                }
                shown += any as usize;
            }
            if std::env::var("WATCH").ok().and_then(|w| w.parse::<usize>().ok()) == Some(si + 1) && frame % std::env::var("EVERY").ok().and_then(|e| e.parse().ok()).unwrap_or(12) == 0 {
                // the creases that are moving: where they aim, where they are
                let moving: Vec<&origami::paper::Bend> = paper.bends.iter().filter(|b| b.made && model.angle(step.from, &b.h) != model.angle(step.to, &b.h)).collect();
                let still: Vec<&origami::paper::Bend> = paper.bends.iter().filter(|b| b.made && model.angle(step.from, &b.h) == model.angle(step.to, &b.h)).collect();
                let mean = |bs: &[&origami::paper::Bend]| bs.iter().map(|b| origami::sim::dihedral(&paper.x, &b.h).0).sum::<f64>() / bs.len().max(1) as f64;
                let aim = moving.iter().map(|b| b.aim).sum::<f64>() / moving.len().max(1) as f64;
                let m = Meter::read(&paper);
                let fast = (0..paper.x.len()).max_by(|&a, &b| (paper.v[a][0].powi(2) + paper.v[a][1].powi(2) + paper.v[a][2].powi(2)).total_cmp(&(paper.v[b][0].powi(2) + paper.v[b][1].powi(2) + paper.v[b][2].powi(2)))).unwrap();
                println!("  fastest {fast} rest {:.3?} at {:.3?} v {:.2?} held {} carried {}", paper.rest[fast], paper.x[fast], paper.v[fast], paper.held[fast].is_some(), paper.carried[fast].is_some());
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
        paper.carry(&[]);
        paper.drive = 1.0;
        let read = Meter::against(&paper, &model, step.to, turned);
        println!("{:>2} {:<30} {:.1} s  {}", si + 1, step.name, frame as f64 * dt, read);
        if std::env::var("WATCH").ok().and_then(|w| w.parse::<usize>().ok()) == Some(si + 1) {
            let d = |a: [f64; 3], b: [f64; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            let mut worst: Vec<(f64, u32, u32)> = paper.edges.iter().map(|&(i, j, l)| ((d(paper.x[i as usize], paper.x[j as usize]) - l) / l, i, j)).collect();
            worst.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
            for (s, i, j) in worst.iter().take(8) {
                println!("  edge {i}-{j} {:+.1}%  rest {:.3?} {:.3?}  at {:.3?} {:.3?}", s * 100.0, paper.rest[*i as usize], paper.rest[*j as usize], paper.x[*i as usize], paper.x[*j as usize]);
            }
            let mut fast: Vec<(f64, usize)> = paper.v.iter().enumerate().map(|(i, v)| (d(*v, [0.0; 3]), i)).collect();
            fast.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (s, i) in fast.iter().take(8) {
                println!("  fast {i} {s:.2}  rest {:.3?}  at {:.3?} held {}", paper.rest[*i], paper.x[*i], paper.held[*i].is_some());
            }
            for &(v, ti, gap, side) in &paper.near {
                let q = paper.tris[ti as usize].map(|i| paper.x[i as usize]);
                let (c, _) = origami::paper::closest(paper.x[v as usize], q);
                let u = [paper.x[v as usize][0] - c[0], paper.x[v as usize][1] - c[1], paper.x[v as usize][2] - c[2]];
                let (e1, e2) = ([q[1][0] - q[0][0], q[1][1] - q[0][1], q[1][2] - q[0][2]], [q[2][0] - q[0][0], q[2][1] - q[0][1], q[2][2] - q[0][2]]);
                let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                if side != 0.0 && (u[0] * n[0] + u[1] * n[1] + u[2] * n[2]) * side < 0.0 {
                    println!("  through v{v} rest {:.3?} at {:.3?}  tri {:?} rest {:.3?}  gap {gap:.4} side {side}", paper.rest[v as usize], paper.x[v as usize], paper.tris[ti as usize], paper.tris[ti as usize].map(|i| paper.rest[i as usize]));
                }
            }
        }
        if read.stretch > 0.5 {
            println!("the sheet is coming apart: stopped");
            break;
        }
    }
    let took = began.elapsed().as_secs_f64();
    println!("{frames} frames in {took:.2} s: {:.2} ms a frame", took * 1000.0 / frames as f64);
    std::fs::write(&out, canvas.png()).unwrap();
}
