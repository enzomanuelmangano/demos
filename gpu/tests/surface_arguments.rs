//! The host refuses a canvas that passes more arguments than its surface registers (Exact cc6cd760,
//! gpu/src/binding.rs; before it, the extra ones went through): the surface is never bound and stays blank, with
//! nothing said by the compiler. So the number in `demos_gpu::REGISTRY` is held here to every `surface=name(…)` in
//! the app's views.
use std::path::{Path, PathBuf};

fn contracts(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            contracts(&path, found);
        } else if path.extension().is_some_and(|e| e == "contract") {
            found.push(path);
        }
    }
}

/// How many arguments `text` opens with, up to the `)` that closes the call.
fn count(text: &str) -> usize {
    let (mut depth, mut commas, mut any, mut quote, mut escaped) = (1, 0, false, None, false);
    for c in text.chars() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 1 => commas += 1,
            _ => {}
        }
        if depth == 0 {
            break;
        }
        any |= !c.is_whitespace();
    }
    if any {
        commas + 1
    } else {
        0
    }
}

#[test]
fn every_canvas_passes_no_more_arguments_than_its_surface_registers() {
    let app = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = vec![app.join("app.contract"), app.join("demos.contract")];
    for dir in ["demos", "home"] {
        contracts(&app.join(dir), &mut files);
    }
    let (mut calls, mut wrong) = (0, Vec::new());
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        for (at, _) in text.match_indices("surface=") {
            let call = &text[at + "surface=".len()..];
            let Some((name, rest)) = call.split_once('(') else { continue };
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                continue;
            }
            calls += 1;
            let passed = count(rest);
            match demos_gpu::REGISTRY.surfaces.iter().find(|s| s.0 == name) {
                Some((_, arity, _)) if passed <= *arity => {}
                Some((_, arity, _)) => wrong.push(format!("{}: {name} passes {passed}, registers {arity}", file.display())),
                None => wrong.push(format!("{}: {name} is not registered", file.display())),
            }
        }
    }
    assert!(calls >= 96, "{calls} canvases found: they are written otherwise now");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn arguments_are_counted_at_the_calls_own_depth() {
    for (text, n) in [(")", 0), (" )", 0), ("a)", 1), ("\"\")", 1), ("a, b)", 2), ("f(a, b), \"x, )\", 'y,')", 3), ("[a, b], {c: 1, d: 2})", 2)] {
        assert_eq!(count(text), n, "{text}");
    }
}
