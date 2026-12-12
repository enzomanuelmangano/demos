//! A small software renderer for looking at a pose without a GPU: z-buffered triangles, two
//! paper colours, crease lines, and a PNG writer. Only for tests and contact sheets.

use crate::mesh::{Model, V3};

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-12);
    [a[0] / l, a[1] / l, a[2] / l]
}

pub struct Camera {
    pub eye: V3,
    pub target: V3,
    pub up: V3,
    /// Half the height of the view at the target, in model units.
    pub half: f64,
}

impl Camera {
    /// Looking at `target` from `yaw` around the z axis and `pitch` above the folded plane.
    pub fn orbit(target: V3, yaw: f64, pitch: f64, half: f64) -> Camera {
        let (y, p) = (yaw.to_radians(), pitch.to_radians());
        let dir = [p.cos() * y.sin(), -p.cos() * y.cos(), p.sin()];
        Camera { eye: [target[0] + dir[0] * 12.0, target[1] + dir[1] * 12.0, target[2] + dir[2] * 12.0], target, up: [0.0, 0.0, 1.0], half }
    }
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
    z: Vec<f64>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Canvas {
        Canvas { w, h, rgb: vec![236; w * h * 3], z: vec![f64::MAX; w * h] }
    }

    /// Draws a pose into the tile at (ox, oy) of size (tw, th). `rank` and `flip` (per face)
    /// spread the layers of a flat stack apart so their order shows.
    pub fn draw(&mut self, m: &Model, x: &[V3], cam: &Camera, tile: (usize, usize, usize, usize), layers: Option<(&[u32], &[bool], f64)>) {
        let (ox, oy, tw, th) = tile;
        let f = norm(sub(cam.target, cam.eye));
        let r = norm(cross(f, cam.up));
        let u = cross(r, f);
        let scale = th as f64 / (2.0 * cam.half);
        let dist = dot(sub(cam.target, cam.eye), f);
        let project = |p: V3| -> (f64, f64, f64) {
            let d = sub(p, cam.eye);
            let depth = dot(d, f);
            let persp = dist / depth.max(0.1);
            (ox as f64 + tw as f64 / 2.0 + dot(d, r) * scale * persp, oy as f64 + th as f64 / 2.0 - dot(d, u) * scale * persp, depth)
        };
        let light = norm([-0.35, -0.5, 0.8]);
        for z in &mut self.z {
            *z = f64::MAX;
        }
        let mut lines: Vec<((f64, f64, f64), (f64, f64, f64))> = Vec::new();
        for (ti, t) in m.tris.iter().enumerate() {
            let face = m.tri_face[ti] as usize;
            let mut p = [x[t[0] as usize], x[t[1] as usize], x[t[2] as usize]];
            let n = norm(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            if let Some((rank, flip, gap)) = layers {
                let s = if flip[face] { -1.0 } else { 1.0 } * rank[face] as f64 * gap;
                for q in &mut p {
                    *q = [q[0] + n[0] * s, q[1] + n[1] * s, q[2] + n[2] * s];
                }
            }
            let toward = dot(n, f) < 0.0;
            let base = if toward { [222.0, 78.0, 60.0] } else { [246.0, 243.0, 236.0] };
            let lit = 0.55 + 0.45 * dot(n, light).abs();
            let col = [(base[0] * lit) as u8, (base[1] * lit) as u8, (base[2] * lit) as u8];
            let s = [project(p[0]), project(p[1]), project(p[2])];
            self.tri(s, col, tile);
            for e in 0..3 {
                lines.push((s[e], s[(e + 1) % 3]));
            }
            let _ = ti;
        }
        // edges of faces (not of the fans inside a face)
        let _ = lines;
        for h in &m.hinges {
            if h.fa == h.fb {
                continue;
            }
            let (fa, fb) = (h.fa as usize, h.fb as usize);
            for (face, other) in [(fa, h.a), (fb, h.b)] {
                let mut p = [x[h.p as usize], x[h.q as usize]];
                if let Some((rank, flip, gap)) = layers {
                    let o = x[other as usize];
                    let n = norm(cross(sub(p[0], o), sub(p[1], o)));
                    let n = if face == fa { n } else { [-n[0], -n[1], -n[2]] };
                    let s = if flip[face] { -1.0 } else { 1.0 } * rank[face] as f64 * gap;
                    for q in &mut p {
                        *q = [q[0] + n[0] * s, q[1] + n[1] * s, q[2] + n[2] * s];
                    }
                }
                self.line(project(p[0]), project(p[1]), [40, 30, 30], tile);
            }
        }
    }

    /// Draws any triangle mesh (a simulated sheet) into a tile: dyed side red, the other white,
    /// shaded by the normals given per vertex (flat per triangle if none).
    pub fn mesh(&mut self, x: &[V3], tris: &[[u32; 3]], cam: &Camera, tile: (usize, usize, usize, usize)) {
        let (ox, oy, tw, th) = tile;
        let f = norm(sub(cam.target, cam.eye));
        let r = norm(cross(f, cam.up));
        let u = cross(r, f);
        let scale = th as f64 / (2.0 * cam.half);
        let dist = dot(sub(cam.target, cam.eye), f);
        let project = |p: V3| -> (f64, f64, f64) {
            let d = sub(p, cam.eye);
            let depth = dot(d, f);
            let persp = dist / depth.max(0.1);
            (ox as f64 + tw as f64 / 2.0 + dot(d, r) * scale * persp, oy as f64 + th as f64 / 2.0 - dot(d, u) * scale * persp, depth)
        };
        let light = norm([-0.35, -0.5, 0.8]);
        for z in &mut self.z {
            *z = f64::MAX;
        }
        for t in tris {
            let p = [x[t[0] as usize], x[t[1] as usize], x[t[2] as usize]];
            let n = norm(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            let base = if dot(n, f) < 0.0 { [222.0, 78.0, 60.0] } else { [246.0, 243.0, 236.0] };
            let lit = 0.5 + 0.5 * dot(n, light).abs();
            self.tri([project(p[0]), project(p[1]), project(p[2])], [(base[0] * lit) as u8, (base[1] * lit) as u8, (base[2] * lit) as u8], tile);
        }
    }

    fn tri(&mut self, s: [(f64, f64, f64); 3], col: [u8; 3], tile: (usize, usize, usize, usize)) {
        let (ox, oy, tw, th) = tile;
        let minx = s.iter().map(|p| p.0).fold(f64::MAX, f64::min).floor().max(ox as f64) as usize;
        let maxx = s.iter().map(|p| p.0).fold(f64::MIN, f64::max).ceil().min((ox + tw - 1) as f64).max(0.0) as usize;
        let miny = s.iter().map(|p| p.1).fold(f64::MAX, f64::min).floor().max(oy as f64) as usize;
        let maxy = s.iter().map(|p| p.1).fold(f64::MIN, f64::max).ceil().min((oy + th - 1) as f64).max(0.0) as usize;
        let area = (s[1].0 - s[0].0) * (s[2].1 - s[0].1) - (s[2].0 - s[0].0) * (s[1].1 - s[0].1);
        if area.abs() < 1e-9 {
            return;
        }
        for py in miny..=maxy {
            for px in minx..=maxx {
                let (fx, fy) = (px as f64 + 0.5, py as f64 + 0.5);
                let w0 = ((s[1].0 - fx) * (s[2].1 - fy) - (s[2].0 - fx) * (s[1].1 - fy)) / area;
                let w1 = ((s[2].0 - fx) * (s[0].1 - fy) - (s[0].0 - fx) * (s[2].1 - fy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * s[0].2 + w1 * s[1].2 + w2 * s[2].2;
                let i = py * self.w + px;
                if z < self.z[i] {
                    self.z[i] = z;
                    self.rgb[i * 3..i * 3 + 3].copy_from_slice(&col);
                }
            }
        }
    }

    fn line(&mut self, a: (f64, f64, f64), b: (f64, f64, f64), col: [u8; 3], tile: (usize, usize, usize, usize)) {
        let (ox, oy, tw, th) = tile;
        let n = ((b.0 - a.0).abs().max((b.1 - a.1).abs()).ceil() as usize).max(1);
        for i in 0..=n {
            let t = i as f64 / n as f64;
            let (x, y, z) = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
            if x < ox as f64 || y < oy as f64 || x >= (ox + tw) as f64 || y >= (oy + th) as f64 {
                continue;
            }
            let i = y as usize * self.w + x as usize;
            if z < self.z[i] + 0.02 {
                self.rgb[i * 3..i * 3 + 3].copy_from_slice(&col);
            }
        }
    }

    pub fn png(&self) -> Vec<u8> {
        let mut raw = Vec::with_capacity((self.w * 3 + 1) * self.h);
        for y in 0..self.h {
            raw.push(0);
            raw.extend_from_slice(&self.rgb[y * self.w * 3..(y + 1) * self.w * 3]);
        }
        let mut z = vec![0x78, 0x01];
        let mut chunks = raw.chunks(65535).peekable();
        while let Some(c) = chunks.next() {
            z.push(chunks.peek().is_none() as u8);
            z.extend_from_slice(&(c.len() as u16).to_le_bytes());
            z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
            z.extend_from_slice(c);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &v in &raw {
            a = (a + v as u32) % 65521;
            b = (b + a) % 65521;
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let mut chunk = |kind: &[u8; 4], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend_from_slice(data);
            let mut crc = 0xffff_ffffu32;
            for &v in &body {
                crc ^= v as u32;
                for _ in 0..8 {
                    crc = if crc & 1 != 0 { 0xedb8_8320 ^ (crc >> 1) } else { crc >> 1 };
                }
            }
            out.extend_from_slice(&body);
            out.extend_from_slice(&(!crc).to_be_bytes());
        };
        let mut head = Vec::new();
        head.extend_from_slice(&(self.w as u32).to_be_bytes());
        head.extend_from_slice(&(self.h as u32).to_be_bytes());
        head.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(b"IHDR", &head);
        chunk(b"IDAT", &z);
        chunk(b"IEND", &[]);
        out
    }
}
