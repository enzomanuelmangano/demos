//! Flat-folded states, exactly.
//!
//! The sheet is a set of convex faces in paper space. Each face carries the isometry that puts it
//! in the folded plane and a key that orders it in the stack (higher is nearer the viewer of the
//! paper's top side at the start). A fold splits the faces a line crosses, reflects one side and
//! re-orders the stack the way paper does. Every state the model passes through is kept per face,
//! so the final crease pattern can replay the whole sequence.

pub type V2 = [f64; 2];

pub fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}
pub fn mul(a: V2, s: f64) -> V2 {
    [a[0] * s, a[1] * s]
}
pub fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
pub fn len(a: V2) -> f64 {
    dot(a, a).sqrt()
}
pub fn unit(a: V2) -> V2 {
    mul(a, 1.0 / len(a))
}

/// `p -> m p + t`, a rotation or a reflection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iso {
    pub m: [f64; 4],
    pub t: V2,
}

impl Iso {
    pub const ID: Iso = Iso { m: [1.0, 0.0, 0.0, 1.0], t: [0.0, 0.0] };

    pub fn apply(&self, p: V2) -> V2 {
        [self.m[0] * p[0] + self.m[1] * p[1] + self.t[0], self.m[2] * p[0] + self.m[3] * p[1] + self.t[1]]
    }
    /// True when the face shows its underside.
    pub fn flipped(&self) -> bool {
        self.m[0] * self.m[3] - self.m[1] * self.m[2] < 0.0
    }
    /// The reflection across the line through `a` and `b`.
    pub fn reflection(a: V2, b: V2) -> Iso {
        let d = unit(sub(b, a));
        let m = [2.0 * d[0] * d[0] - 1.0, 2.0 * d[0] * d[1], 2.0 * d[0] * d[1], 2.0 * d[1] * d[1] - 1.0];
        let ma = [m[0] * a[0] + m[1] * a[1], m[2] * a[0] + m[3] * a[1]];
        Iso { m, t: sub(a, ma) }
    }
    /// `self` first, then `after`.
    pub fn then(&self, after: &Iso) -> Iso {
        let (a, b) = (&after.m, &self.m);
        Iso {
            m: [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3]],
            t: after.apply(self.t),
        }
    }
    pub fn near(&self, o: &Iso) -> bool {
        self.m.iter().zip(o.m.iter()).all(|(a, b)| (a - b).abs() < 1e-9) && (self.t[0] - o.t[0]).abs() < 1e-9 && (self.t[1] - o.t[1]).abs() < 1e-9
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub iso: Iso,
    pub key: i32,
}

#[derive(Clone, Debug)]
pub struct Face {
    /// Paper-space outline, counter-clockwise.
    pub poly: Vec<V2>,
    pub iso: Iso,
    pub key: i32,
    /// Bit set of tags an op left on the face.
    pub tags: u32,
    /// The pose at the end of every recorded state.
    pub hist: Vec<Pose>,
}

impl Face {
    pub fn folded(&self) -> Vec<V2> {
        self.poly.iter().map(|p| self.iso.apply(*p)).collect()
    }
    pub fn centroid(&self) -> V2 {
        let n = self.poly.len() as f64;
        let s = self.poly.iter().fold([0.0, 0.0], |a, p| add(a, *p));
        self.iso.apply(mul(s, 1.0 / n))
    }
    pub fn paper_centroid(&self) -> V2 {
        let n = self.poly.len() as f64;
        mul(self.poly.iter().fold([0.0, 0.0], |a, p| add(a, *p)), 1.0 / n)
    }
    pub fn has(&self, tag: u32) -> bool {
        self.tags & tag != 0
    }
}

pub struct Fold<'a> {
    pub a: V2,
    pub b: V2,
    /// A point on the side that moves.
    pub side: V2,
    /// Which faces the fold goes through (asked before the split).
    pub through: &'a dyn Fn(&Face) -> bool,
    /// Which pieces on the moving side move (asked after the split).
    pub piece: &'a dyn Fn(&Face) -> bool,
    /// Away from the viewer: the flap goes under what it lands on.
    pub mountain: bool,
    pub tag: u32,
}

pub struct Sheet {
    pub faces: Vec<Face>,
    pub states: usize,
}

fn area(poly: &[V2]) -> f64 {
    let mut s = 0.0;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        s += a[0] * b[1] - a[1] * b[0];
    }
    s / 2.0
}

/// Strict overlap of two convex polygons (separating axes), whatever their winding.
pub fn overlap(a: &[V2], b: &[V2]) -> bool {
    for poly in [a, b] {
        for i in 0..poly.len() {
            let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
            let n = [-(q[1] - p[1]), q[0] - p[0]];
            let l = len(n);
            if l < 1e-12 {
                continue;
            }
            let span = |pts: &[V2]| pts.iter().fold((f64::MAX, f64::MIN), |(lo, hi), v| {
                let x = dot(*v, n) / l;
                (lo.min(x), hi.max(x))
            });
            let ((alo, ahi), (blo, bhi)) = (span(a), span(b));
            if ahi.min(bhi) - alo.max(blo) < 1e-6 {
                return false;
            }
        }
    }
    true
}

impl Sheet {
    pub fn new(paper: &[V2]) -> Sheet {
        Sheet { faces: vec![Face { poly: paper.to_vec(), iso: Iso::ID, key: 0, tags: 0, hist: vec![] }], states: 0 }
    }

    /// Records the current pose of every face as the next state.
    pub fn record(&mut self) {
        for f in &mut self.faces {
            f.hist.push(Pose { iso: f.iso, key: f.key });
        }
        self.states += 1;
    }

    /// Puts every face back in the pose of a recorded state (the splits made since stay).
    pub fn restore(&mut self, state: usize) {
        for f in &mut self.faces {
            f.iso = f.hist[state].iso;
            f.key = f.hist[state].key;
        }
    }

    /// Cuts the faces `through` accepts along the folded-space line a-b.
    pub fn split(&mut self, a: V2, b: V2, through: &dyn Fn(&Face) -> bool) {
        let d = unit(sub(b, a));
        let n = [-d[1], d[0]];
        let mut out = Vec::with_capacity(self.faces.len() + 8);
        for f in self.faces.drain(..) {
            if !through(&f) {
                out.push(f);
                continue;
            }
            let s: Vec<f64> = f.poly.iter().map(|p| {
                let x = dot(sub(f.iso.apply(*p), a), n);
                if x.abs() < 1e-7 { 0.0 } else { x }
            }).collect();
            if s.iter().all(|x| *x >= 0.0) || s.iter().all(|x| *x <= 0.0) {
                out.push(f);
                continue;
            }
            let (mut pos, mut neg) = (Vec::new(), Vec::new());
            let m = f.poly.len();
            for i in 0..m {
                let (p, q, si, sj) = (f.poly[i], f.poly[(i + 1) % m], s[i], s[(i + 1) % m]);
                if si >= 0.0 {
                    pos.push(p);
                }
                if si <= 0.0 {
                    neg.push(p);
                }
                if (si > 0.0 && sj < 0.0) || (si < 0.0 && sj > 0.0) {
                    let t = si / (si - sj);
                    let c = add(p, mul(sub(q, p), t));
                    pos.push(c);
                    neg.push(c);
                }
            }
            for part in [pos, neg] {
                if area(&part).abs() > 1e-10 {
                    out.push(Face { poly: part, ..f.clone() });
                }
            }
        }
        self.faces = out;
    }

    fn moving(&mut self, f: &Fold) -> Vec<usize> {
        self.split(f.a, f.b, f.through);
        let d = unit(sub(f.b, f.a));
        let n = [-d[1], d[0]];
        let sign = dot(sub(f.side, f.a), n).signum();
        (0..self.faces.len())
            .filter(|&i| {
                let face = &self.faces[i];
                (f.through)(face) && sign * dot(sub(face.centroid(), f.a), n) > 1e-7 && (f.piece)(face)
            })
            .collect()
    }

    /// A flat fold: the moving pieces are reflected and land, in reverse order, on top of
    /// (valley) or under (mountain) everything they cover.
    pub fn fold(&mut self, f: &Fold) -> usize {
        let moved = self.moving(f);
        assert!(!moved.is_empty(), "the fold moves nothing");
        let refl = Iso::reflection(f.a, f.b);
        let is_moved: Vec<bool> = (0..self.faces.len()).map(|i| moved.contains(&i)).collect();
        let landed: Vec<Vec<V2>> = moved.iter().map(|&i| self.faces[i].folded().iter().map(|p| refl.apply(*p)).collect()).collect();
        let covered: Vec<i32> = (0..self.faces.len())
            .filter(|&i| !is_moved[i] && {
                let fp = self.faces[i].folded();
                landed.iter().any(|l| overlap(l, &fp))
            })
            .map(|i| self.faces[i].key)
            .collect();
        let n = moved.len() as i32;
        let mut order = moved.clone();
        order.sort_by_key(|&i| -self.faces[i].key);
        if covered.is_empty() {
            // nothing underneath: the flap keeps its own slots, reversed
            let mut keys: Vec<i32> = order.iter().map(|&i| self.faces[i].key).collect();
            keys.reverse();
            for (&i, k) in order.iter().zip(keys) {
                self.faces[i].key = k;
            }
        } else if !f.mountain {
            let base = *covered.iter().max().unwrap();
            for (i, face) in self.faces.iter_mut().enumerate() {
                if !is_moved[i] && face.key > base {
                    face.key += n;
                }
            }
            for (j, &i) in order.iter().enumerate() {
                self.faces[i].key = base + 1 + j as i32;
            }
        } else {
            let base = *covered.iter().min().unwrap();
            for (i, face) in self.faces.iter_mut().enumerate() {
                if !is_moved[i] && face.key < base {
                    face.key -= n;
                }
            }
            for (j, &i) in order.iter().enumerate() {
                self.faces[i].key = base - n + j as i32;
            }
        }
        for &i in &moved {
            let face = &mut self.faces[i];
            face.iso = face.iso.then(&refl);
            face.tags |= f.tag;
        }
        moved.len()
    }

    /// An inside reverse fold: the tip is reflected and tucked between the two halves of the
    /// flap it belongs to. `front` says which half a face is in. Each half of the tip reverses
    /// its own order and stays on its own side.
    pub fn reverse(&mut self, f: &Fold, front: &dyn Fn(&Face) -> bool) -> usize {
        let moved = self.moving(f);
        assert!(!moved.is_empty(), "the reverse fold moves nothing");
        let refl = Iso::reflection(f.a, f.b);
        let is_moved: Vec<bool> = (0..self.faces.len()).map(|i| moved.contains(&i)).collect();
        // the gap: just above the highest back-half face that stays and that the tip lands on
        let landed: Vec<Vec<V2>> = moved.iter().map(|&i| self.faces[i].folded().iter().map(|p| refl.apply(*p)).collect()).collect();
        let stays_back = |i: usize, s: &Sheet| !is_moved[i] && !front(&s.faces[i]);
        let mut gap: Option<i32> = None;
        for i in 0..self.faces.len() {
            if stays_back(i, self) {
                let fp = self.faces[i].folded();
                let near = (f.through)(&self.faces[i]) || landed.iter().any(|l| overlap(l, &fp));
                if near {
                    gap = Some(gap.map_or(self.faces[i].key, |g| g.max(self.faces[i].key)));
                }
            }
        }
        let base = gap.expect("the reverse fold has no back half to sit on");
        let n = moved.len() as i32;
        for (i, face) in self.faces.iter_mut().enumerate() {
            if !is_moved[i] && face.key > base {
                face.key += n;
            }
        }
        let mut back: Vec<usize> = moved.iter().copied().filter(|&i| !front(&self.faces[i])).collect();
        let mut fr: Vec<usize> = moved.iter().copied().filter(|&i| front(&self.faces[i])).collect();
        back.sort_by_key(|&i| -self.faces[i].key);
        fr.sort_by_key(|&i| -self.faces[i].key);
        for (j, &i) in back.iter().chain(fr.iter()).enumerate() {
            self.faces[i].key = base + 1 + j as i32;
        }
        for &i in &moved {
            let face = &mut self.faces[i];
            face.iso = face.iso.then(&refl);
            face.tags |= f.tag;
        }
        moved.len()
    }

    /// The paper edges two faces share, as (face, face, a, b) in paper space.
    pub fn shared_edges(&self) -> Vec<(usize, usize, V2, V2)> {
        let mut out = Vec::new();
        for i in 0..self.faces.len() {
            for j in i + 1..self.faces.len() {
                let (fa, fb) = (&self.faces[i].poly, &self.faces[j].poly);
                for u in 0..fa.len() {
                    let (a0, a1) = (fa[u], fa[(u + 1) % fa.len()]);
                    let d = sub(a1, a0);
                    let l = len(d);
                    let dir = mul(d, 1.0 / l);
                    for v in 0..fb.len() {
                        let (b0, b1) = (fb[v], fb[(v + 1) % fb.len()]);
                        let off = |p: V2| {
                            let r = sub(p, a0);
                            (r[0] * dir[1] - r[1] * dir[0]).abs()
                        };
                        if off(b0) > 1e-7 || off(b1) > 1e-7 {
                            continue;
                        }
                        let (t0, t1) = (dot(sub(b0, a0), dir), dot(sub(b1, a0), dir));
                        let (lo, hi) = (t0.min(t1).max(0.0), t0.max(t1).min(l));
                        if hi - lo > 1e-7 {
                            out.push((i, j, add(a0, mul(dir, lo)), add(a0, mul(dir, hi))));
                        }
                    }
                }
            }
        }
        out
    }

    /// The largest gap, over every recorded state, between the two images of a shared paper
    /// edge: zero when the paper is never torn.
    pub fn tear(&self) -> (f64, usize) {
        let mut worst = (0.0, 0);
        for (i, j, a, b) in self.shared_edges() {
            for s in 0..self.states {
                for p in [a, b] {
                    let g = len(sub(self.faces[i].hist[s].iso.apply(p), self.faces[j].hist[s].iso.apply(p)));
                    if g > worst.0 {
                        worst = (g, s);
                    }
                }
            }
        }
        worst
    }
}
