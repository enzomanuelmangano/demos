//! Origami crane: a square of paper folded into the traditional crane (orizuru), step by step.
//!
//! The geometry is the `origami` crate's: exact flat states from reflections, and the motion
//! between them from a kinematic guess corrected into inextensible paper. Each step is solved
//! once, the first time it is shown, and kept as frames; a draw interpolates two of them.
//!
//! One input, a string: empty plays the demo; otherwise it is a lab view, tokens joined by `_`
//! (`s9.5` step 9 half way, `y24` yaw, `p38` pitch, `z1.2` zoom, `g4` layer gap in thousandths,
//! `a` auto-play), so a URL fixes exactly what is drawn.

use exact_gpu::wgpu;
use exact_gpu::{Frame, InputEvent, PointerPhase, Surface, SurfaceError, Value};
use origami::live::Live;
use origami::paper::Params;
use origami::play::{stood, Act, Scene};

use crate::ui_scroll::{Snap, UiScroll, FAST};
use crate::{gfx, shaders};
use shaders::origami_crane::{entry, module, Uniforms, GROUP_0, SHADOW_MAP, U};
use shaders::origami_crane_shadow as caster;

const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth24Plus;
/// The paper's motion, solved ahead (packages/origami/examples/bake.rs writes it).
static BAKE: &[u8] = include_bytes!("origami_crane.bake");
/// Floats per vertex: position, normal, (paper xy, depth in the stack, 1 on the table), distance to four creases, the state each was made in.
const STRIDE: usize = 18;
/// Texels across the shadow map.
const SHADOW: u32 = 2048;


/// The demo's surface.
pub fn surface() -> Box<dyn Surface> {
    Box::new(OrigamiCrane::default())
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct View {
    /// Step and progress through it: 9.5 is half way through step 9.
    at: f64,
    yaw: f64,
    pitch: f64,
    zoom: f64,
    /// Space between layers of the stack, model units.
    gap: f64,
    auto: bool,
    /// How far above the table the paper is held.
    lift: f64,
    /// A debug view of the shader (0 none).
    debug: f32,
    /// The paper simulated as it is drawn (`origami::live`), folded up to this step (0: the
    /// baked motion).
    live: usize,
}

impl Default for View {
    fn default() -> Self {
        View { at: 0.0, yaw: 20.0, pitch: 42.0, zoom: 1.0, gap: 0.00015, auto: true, lift: 0.0, debug: 0.0, live: 0 }
    }
}

fn parse(spec: &str) -> View {
    let mut v = View { auto: false, ..View::default() };
    for token in spec.split('_').filter(|t| !t.is_empty()) {
        let (key, value) = token.split_at(1);
        let n: f64 = value.parse().unwrap_or(0.0);
        match key {
            "s" => v.at = n,
            "y" => v.yaw = n,
            "p" => v.pitch = n,
            "z" => v.zoom = n.max(0.05),
            "g" => v.gap = n / 1000.0,
            "a" => v.auto = true,
            "d" => v.debug = n as f32,
            "n" => v.live = if n >= 1.0 { n as usize } else { 9 },
            _ => {}
        }
    }
    v
}


/// How far the camera stands from the paper, in the paper's reach: the closer, the wider the
/// lens that frames it and the stronger the perspective.
const LENS: f32 = 2.15;
/// How long the paper takes to arrive when the demo opens.
const ARRIVE_MS: f64 = 1400.0;
/// Degrees the paper turns per point of drag, sideways and up and down.
const ORBIT: f64 = 0.3;
const TILT: f64 = 0.22;
/// The camera's pitch at rest, and how far a drag may take it: from nearly level with the
/// table to straight above it.
const PITCH: f64 = 44.0;
const PITCHES: (f64, f64) = (7.0, 86.0);
/// How close and how far a pinch may bring the paper.
const ZOOMS: (f64, f64) = (0.6, 2.6);
/// Points of scroll from one resting point of the fold to the next.
const STOP: f64 = 220.0;
/// How fast a turn of the paper dies away after the finger lets go, per second.
const COAST: f64 = 4.5;
/// Seconds a turn of the paper and standing the crane up take when an arrow plays them.
const TURN_S: f64 = 0.75;
const STAND_S: f64 = 0.7;
/// How many times longer than its travel alone would give it a reverse fold takes.
const REVERSE: f64 = 1.8;
/// How far through a fold the page's words pass to the next act: late, when the fold can be
/// seen to be made, but before the paper has settled.
const WORDS_AT: f64 = 0.8;
/// How far past an end the list is pulled before it is felt, points.
const PAST: f64 = 14.0;
/// The crane's flight: seconds it takes to rise, how high it hovers (model units), seconds a
/// beat of its wings takes, how far they rise and fall about level (shares of the last fold's
/// motion: raised is negative), and how much the body rides each beat.
const FLY_S: f64 = 1.5;
const HOVER: f64 = 1.15;
const BEAT_S: f64 = 1.7;
const BEAT: (f64, f64) = (-0.14, 0.075);
const RIDE: f64 = 0.07;
/// How long the page takes to write an act's words out, ms (its longest line, and a margin).
const WRITE_MS: f64 = 2600.0;
/// The paginator: a dot's size, the width of the one the paper is at, and the space between two.
const DOT: f64 = 6.0;
const DOT_ON: f64 = 16.0;
const DOT_GAP: f64 = 8.0;
/// The fold's spring: its rate times an act's seconds (6.6 settles to a hundredth in that time).
const SPRING: f64 = 6.6;
/// The camera's answer to the fold: it leans a little the way the paper goes and draws back
/// while it moves, on a spring of its own that comes to rest just after the paper does.
const LEAN: f64 = 2.4;
const DRAW: f64 = 0.03;
const FOLLOW: (f64, f64) = (11.0, 0.62);

#[derive(Default)]
struct OrigamiCrane {
    view: View,
    lab: bool,
    /// The demo's own place in the fold (the lab's comes from its URL).
    at: f64,
    /// Every act of the fold and the points it runs between (`Scene::plan`), with the seconds
    /// an arrow takes to play it.
    plan: Vec<(f64, f64, Act, f64)>,
    /// The invisible list under the page's lower part: its offset is the place in the fold,
    /// `STOP` points an act, resting only between acts.
    scroll: Option<UiScroll>,
    /// The resting point an arrow (or a key, or a wheel left alone) plays the fold to.
    drive: Option<f64>,
    /// The speed the spring carries the fold at, acts a second.
    pace: f64,
    /// The place last drawn, and the camera's spring after the fold's speed: where it is and
    /// how fast it moves.
    drawn: Option<f64>,
    sway: (f64, f64),
    /// How many times the page's arrows had been pressed when last bound (next, back), and the
    /// resting point last told to the page.
    pressed: Option<(f64, f64)>,
    told: Option<usize>,
    wheel_ms: Option<f64>,
    /// Canvas size in points, and how much of it the page covers at the top and at the bottom:
    /// the bottom is where the list is.
    size: (f64, f64),
    insets: (f64, f64),
    /// How far above the canvas's bottom the paginator's row is centred, and how much of the
    /// arrival is done (the dots come in with the paper).
    dots_bottom: f64,
    here: f64,
    /// What dragging the paper has done to the camera: degrees round it and over it, and a zoom.
    orbit: (f64, f64),
    zoom: f64,
    /// Degrees a second the camera still turns at, after a finger let go.
    spin: (f64, f64),
    /// How far the finished crane has risen off the table (0 on it, 1 hovering), and how many
    /// beats its wings have made.
    fly: f64,
    beat: f64,
    /// How high above the table the paper is drawn, model units.
    aloft: f64,
    /// For what the hand feels (`feel`): the place last felt, the resting point the paper has
    /// landed on, when the last tick was, whether the list is past an end, and the wing beats felt.
    felt: Option<f64>,
    landed: Option<usize>,
    felt_ms: f64,
    past: bool,
    beats: u32,
    /// The camera goes back to where it started (a double tap).
    home: bool,
    /// Fingers on the paper: id, where, when it last moved.
    fingers: Vec<(u32, f32, f32)>,
    moved_ms: f64,
    /// The last tap: when and where.
    tap: Option<(f64, f32, f32)>,
    down: Option<(f64, f32, f32, bool)>,
    stepped_ms: Option<f64>,
    /// When the demo first drew.
    born_ms: Option<f64>,
    /// The act last announced.
    said: Option<usize>,
    posted: Vec<String>,
    /// The page is writing an act's words out, since when.
    writing: bool,
    written_ms: Option<f64>,
    scene: Option<Scene>,
    started: Option<f64>,
    vertices: Vec<f32>,
    gpu: Option<Gpu>,
    /// The simulated paper, and when it finished its step (it rests a moment before the next).
    live: Option<Live>,
    rested_ms: Option<f64>,
}

struct Gpu {
    format: wgpu::TextureFormat,
    generation: u32,
    size: (u32, u32),
    pipeline: wgpu::RenderPipeline,
    /// The same, without writing depth: for what is drawn over the paper and the table.
    overlay: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    bind: wgpu::BindGroup,
    mesh: wgpu::Buffer,
    capacity: u64,
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    shadow: wgpu::TextureView,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_bind: wgpu::BindGroup,
}

type M4 = [[f32; 4]; 4];

fn mul(a: &M4, b: &M4) -> M4 {
    let mut m = [[0.0; 4]; 4];
    for (i, row) in m.iter_mut().enumerate() {
        for (j, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    m
}

/// The view-projection (rows) and the eye of an orbit camera looking at `target`, which is
/// drawn `shift` of the canvas's half height above its middle.
fn camera(view: &View, target: [f32; 3], reach: f32, aspect: f32, shift: f32) -> (M4, [f32; 3]) {
    let (y, p) = ((view.yaw as f32).to_radians(), (view.pitch as f32).to_radians());
    // The camera keeps one lens and moves: it stands as far off as the paper is big (and comes
    // closer to zoom), so the paper is seen with the same perspective whatever its size. With
    // the camera fixed and the lens narrowed onto a smaller model, the small square the sheet
    // collapses into looked flat, as if drawn without perspective.
    // (a little over twice the paper's reach away: a lens of about 55 degrees, wide enough
    // that what stands nearer the camera is plainly bigger. From 4.5 times away, a lens of 28
    // degrees, the layers of the sheet as it collapses, one above the other, were all the same
    // size, and the fold looked drawn in parallel projection.)
    let dist = (LENS * reach / view.zoom as f32).max(reach * 1.3 + 0.4);
    let dir = [p.cos() * y.sin(), -p.cos() * y.cos(), p.sin()];
    let eye = [target[0] + dir[0] * dist, target[1] + dir[1] * dist, target[2] + dir[2] * dist];
    let f = [-dir[0], -dir[1], -dir[2]];
    let norm = |v: [f32; 3]| {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
        [v[0] / l, v[1] / l, v[2] / l]
    };
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let r = norm(cross(f, [0.0, 0.0, 1.0]));
    let up = cross(r, f);
    let look: M4 = [[r[0], r[1], r[2], -dot(r, eye)], [up[0], up[1], up[2], -dot(up, eye)], [-f[0], -f[1], -f[2], dot(f, eye)], [0.0, 0.0, 0.0, 1.0]];
    // the paper's reach from the target fills the narrower side at zoom 1
    let half_w = reach * 1.12 * aspect.max(1.0) / view.zoom as f32;
    let (near, far) = (0.3, 400.0);
    let sx = dist / half_w;
    let sy = sx * aspect;
    let proj: M4 = [[sx, 0.0, 0.0, 0.0], [0.0, sy, -shift, 0.0], [0.0, 0.0, far / (near - far), near * far / (near - far)], [0.0, 0.0, -1.0, 0.0]];
    (mul(&proj, &look), eye)
}

/// What the page tells the reader to do in an act: its name and the instruction (what the hands
/// do, and what the paper should look like after). `name` is the name of the act's step in the
/// crane's sequence (`origami::crane`); a turn of the paper is told by the step it comes before.
fn words(act: Act, name: &str) -> (&'static str, &'static str) {
    match (act, name) {
        (Act::Fly, _) => ("Let it fly", "Hold it under the wings and pull the tail gently: the wings beat. Now you can look at it from below, too."),
        (Act::Stand, _) => ("Pick it up", "Lift the model and hold it by the base of its body."),
        (Act::Turn(_), "fold edge to edge") => ("Turn the paper over", "Flip the sheet so its white side faces up. The next two creases are made from this side."),
        (Act::Turn(_), "crease the front, left edge") => ("Turn the square over", "Flip the square to work on its other face."),
        (Act::Turn(_), "crease the back, left edge") => ("Turn it over", "Flip the model. The same five folds and the petal fold are made on the back."),
        (Act::Turn(_), "narrow the front, left edge") => ("Turn it over", "Flip the model back to its front."),
        (Act::Turn(_), "narrow the back, left edge") => ("Turn it over", "Flip the model to narrow the back the same way."),
        (Act::Turn(_), _) => ("Turn it over", "Flip it back. The two thin points at the bottom become the neck and the tail."),
        (_, "fold corner to corner") => ("Fold corner to corner", "Bring one corner onto the opposite one, folding on the pencilled line. Press the fold flat."),
        (_, "fold the other diagonal") => ("Fold the other diagonal", "Now join the other two corners on the pencilled line, and press flat."),
        (_, "fold edge to edge") => ("Fold edge to edge", "Fold the sheet in half, one edge onto the opposite edge, and press flat."),
        (_, "fold the other way") => ("Fold in half the other way", "Fold in half once more, this time joining the other two edges."),
        (Act::Fold(1), _) => ("Unfold", "Open the sheet flat again. You only needed the crease."),
        (Act::Fold(3), _) => ("Unfold", "Open it flat. You should see two creases crossing in the middle."),
        (Act::Fold(5), _) => ("Unfold", "Open it flat again."),
        (Act::Fold(7), _) => ("Unfold", "Open it flat. Four creases should now cross in the middle, like a star."),
        (_, "collapse into the square base") => ("Collapse into a square", "Push the middle up and bring the four corners together underneath. The creases fold the sides in by themselves. Then lay it flat: a small square."),
        // the petal fold, prepared: three creases first, then the fold on them
        (_, "crease the front, left edge") => ("Fold the left edge in", "The petal fold needs three creases first. Take the lower left edge of the top flap and fold it to the centre line."),
        (_, "crease the front, right edge") => ("Fold the right edge in", "Do the same with the lower right edge. The two meet in the middle, like a kite."),
        (_, "crease the front, top corner") => ("Fold the top down", "Fold the top corner down over the two flaps, along their upper edges. Crease it well."),
        (_, "open the front, top corner") => ("Lift the top back", "Unfold the top corner. It was only there to make the crease."),
        (_, "open the front, edges") => ("Open the two edges", "Unfold both side flaps. You now have three creases on the square: the next fold follows them."),
        (_, "petal fold the front") => ("Petal fold", "Lift the bottom corner of the top layer up, hinging on the crease across. The two sides swing in on the slanted creases and meet in the middle. Press flat."),
        (_, "crease the back, left edge") => ("Fold the left edge in", "As on the front: the lower left edge of the top flap to the centre line."),
        (_, "crease the back, right edge") => ("Fold the right edge in", "And the lower right edge, to meet it."),
        (_, "crease the back, top corner") => ("Fold the top down", "The top corner down over the two flaps. Crease it well."),
        (_, "open the back, top corner") => ("Lift the top back", "Unfold the top corner."),
        (_, "open the back, edges") => ("Open the two edges", "Unfold both side flaps: three creases again."),
        (_, "petal fold the back") => ("Petal fold", "Lift the bottom corner up on the crease across, let the sides swing in, press flat. Both faces are now long diamonds."),
        (_, "narrow the front, left edge") => ("Narrow the left side", "Fold the lower left edge of the top layer in to the centre line."),
        (_, "narrow the front, right edge") => ("Narrow the right side", "Fold the lower right edge in to meet it. The bottom is now a thin point."),
        (_, "narrow the back, left edge") => ("Narrow one side", "Fold one lower edge of this face in to the centre line, as you did on the front."),
        (_, "narrow the back, right edge") => ("Narrow the other side", "Fold the other lower edge in to meet it."),
        (_, "reverse fold the neck") => ("Raise the neck", "An inside reverse fold. Open the left side of the model like a page, swing the thin point up between the two halves, and close the model on it."),
        (_, "reverse fold the tail") => ("Raise the tail", "The same on the right: open that side, swing the other point up between the halves, close."),
        (_, "reverse fold the head") => ("Fold the head", "Open the end of the neck, push its tip down between the two layers, and close it. That is the beak."),
        (_, "fold the wings down") => ("Pull the wings down", "Pull the two wings gently down and apart until they are level. The body opens and rounds out."),
        _ => ("Fold", "Fold on the pencilled line and press flat."),
    }
}

impl OrigamiCrane {
    /// The plan, made once the scene is there.
    fn ensure(&mut self) {
        let Some(scene) = &self.scene else { return };
        if self.plan.is_empty() {
            let pace = scene.pace.clone();
            self.plan = scene
                .plan()
                .into_iter()
                .map(|(from, to, act)| {
                    let seconds = match act {
                        Act::Turn(_) => TURN_S,
                        Act::Stand => STAND_S,
                        Act::Fly => FLY_S,
                        // (a reverse fold is three motions, open, swing and close: it is given the time)
                        Act::Fold(step) => pace.get(step).copied().unwrap_or(1.2) * if step + 1 == pace.len() { 0.75 } else if scene.crane.steps[step].name.starts_with("reverse") { REVERSE } else { 1.0 },
                    };
                    (from, to, act, seconds)
                })
                .collect();
            // one act more, past the last fold: the finished crane leaves the table
            if let Some(&(_, end, ..)) = self.plan.last() {
                self.plan.push((end, end, Act::Fly, FLY_S));
            }
            self.zoom = 1.0;
        }
        let (max, port) = (self.plan.len() as f64 * STOP, self.size.0.max(1.0));
        match &mut self.scroll {
            Some(s) => {
                s.max = max;
                s.port = port;
            }
            None => self.scroll = Some(UiScroll::new(0.0, max, port, FAST, Snap::IntervalCurrent(STOP))),
        }
    }

    /// The place in the fold, in acts: 3.5 is half way through the fourth.
    fn place(&self) -> f64 {
        self.scroll.as_ref().map_or(0.0, |s| (s.offset / STOP).clamp(0.0, self.plan.len() as f64))
    }

    /// The point of the sequence (`View::at`) the place `p` is.
    fn at_of(&self, p: f64) -> f64 {
        let Some(last) = self.plan.len().checked_sub(1) else { return 0.0 };
        let i = (p.floor().max(0.0) as usize).min(last);
        let (from, to, ..) = self.plan[i];
        // The sequence eases every act in and out by itself (a smoothstep of the act's own
        // time). Here that is undone, so the paper goes through an act evenly with the place:
        // under a finger it follows the finger exactly, and let go, the spring that carries it
        // on is the only easing there is.
        let f = (p - i as f64).clamp(0.0, 1.0);
        let even = 0.5 - ((1.0 - 2.0 * f).asin() / 3.0).sin();
        from + (to - from) * even
    }

    /// Carries the fold toward the resting point an arrow asked for, on a spring: it leaves at
    /// once, takes most of the way quickly and settles for a long time, never past the rest
    /// (paper folded flat cannot go further). The spring is as quick as the act is short, and a
    /// second press while it moves keeps the speed it has. Whether it is still on its way.
    fn play(&mut self, dt: f64) -> bool {
        let Some(goal) = self.drive else {
            self.pace = 0.0;
            return false;
        };
        if self.plan.is_empty() {
            self.drive = None;
            return false;
        }
        let mut p = self.place();
        let steps = (dt * 240.0).ceil().max(1.0);
        let h = dt / steps;
        for _ in 0..steps as usize {
            let left = goal - p;
            let act = if left > 0.0 { (p + 1e-9).floor() } else { (p - 1e-9).ceil() - 1.0 };
            let seconds = self.plan[(act.max(0.0) as usize).min(self.plan.len() - 1)].3;
            // critically damped, settled (to a hundredth) in about the act's own time
            let w = SPRING / seconds;
            self.pace += (w * w * left - 2.0 * w * self.pace) * h;
            // (one act does not rush: no faster than an act and a half in its own time. With
            // more acts still to go, because the arrow was pressed again and again, it makes up
            // the ground: almost as much faster again for each one it is behind)
            let top = 1.5 / seconds * (1.0 + 0.9 * (left.abs() - 1.0).max(0.0));
            self.pace = self.pace.clamp(-top, top);
            p += self.pace * h;
        }
        if (goal - p).abs() < 4e-4 && self.pace.abs() < 0.02 {
            (p, self.pace, self.drive) = (goal, 0.0, None);
        }
        if let Some(s) = &mut self.scroll {
            s.set_offset(p * STOP);
        }
        self.drive.is_some()
    }

    /// An arrow (or a key) asks for the resting point `by` on from `from`. The press is felt
    /// at once: a tick when the paper will move, a hard stop when there is nowhere left to go.
    fn press(&mut self, from: f64, by: f64) {
        let to = (from + by).clamp(0.0, self.plan.len().max(1) as f64);
        self.posted.push(if to == from { "haptic:limit" } else { "haptic:tick" }.into());
        self.drive = Some(to);
    }

    /// What the hand feels, as paper would give it. Nothing is felt for what only the eye
    /// follows (the words changing, the camera turning):
    /// - a fold landing: the paper coming to rest on a resting point, once, as it closes. How
    ///   hard depends on what landed: a crease pressed is light and crisp, the collapse and
    ///   the petal folds (the whole sheet moving) are heavier, paper opened flat or turned
    ///   over is soft, the last fold, which finishes the crane, is the success pattern, and a
    ///   fold undone is always soft. An arrow pressed several times is felt landing once, at
    ///   the end of its run;
    /// - under a finger, each resting point passed is a tick, as a detent;
    /// - the list pulled past either end is a hard stop, once a pull;
    /// - the crane leaving the table is soft, and so are its first three wing beats (then
    ///   it flies in silence), and so is its coming back down.
    fn feel(&mut self, now: f64) {
        let Some(scroll) = &self.scroll else { return };
        let (p, held, acts) = (self.place(), scroll.dragging(), self.plan.len());
        let (offset, max) = (scroll.offset, scroll.max);
        let Some(before) = self.felt.replace(p) else {
            self.landed = Some(p.round() as usize);
            return;
        };
        // past an end
        let past = offset < -PAST || offset > max + PAST;
        if past && !self.past {
            self.posted.push("haptic:limit".into());
        }
        self.past = past;
        let k = p.round().max(0.0) as usize;
        if self.landed.is_some_and(|l| (p - l as f64).abs() > 0.2) {
            self.landed = None;
        }
        if held {
            // a detent: the resting point the finger has just crossed
            let crossed = (before - k as f64) * (p - k as f64) <= 0.0 && before != p;
            if crossed && self.landed != Some(k) && now - self.felt_ms >= 40.0 {
                self.posted.push("haptic:tick".into());
                (self.landed, self.felt_ms) = (Some(k), now);
            }
        } else if (p - k as f64).abs() < 0.04 && self.landed != Some(k) && self.drive.is_none_or(|goal| goal == k as f64) {
            let last = self.scene.as_ref().map_or(0, |s| s.crane.steps.len());
            let kind = if before > k as f64 || k == 0 {
                // a fold undone, or the crane back on the table
                Some("impact-soft")
            } else {
                match self.plan[(k - 1).min(acts - 1)].2 {
                    Act::Turn(_) | Act::Stand => Some("impact-soft"),
                    Act::Fly => None,
                    Act::Fold(step) if step + 1 == last => Some("success"),
                    Act::Fold(step) => {
                        let name = self.scene.as_ref().map_or("", |s| s.crane.steps[step].name);
                        // the whole sheet moving is heavier; paper opened again is soft
                        if name.starts_with("collapse") || name.starts_with("petal") {
                            Some("impact-medium")
                        } else if name.starts_with("open") {
                            Some("impact-soft")
                        } else {
                            Some("impact-light")
                        }
                    }
                }
            };
            if let Some(kind) = kind {
                self.posted.push(format!("haptic:{kind}"));
            }
            (self.landed, self.felt_ms) = (Some(k), now);
        }
        // the flight
        let table = acts as f64 - 1.0;
        if before <= table + 0.03 && p > table + 0.03 {
            self.posted.push("haptic:impact-soft".into());
        }
        if self.fly < 0.5 {
            self.beats = 0;
        } else if self.fly > 0.97 {
            // (a beat is felt as the wings start down)
            let beats = (self.beat + 0.25).floor() as u32;
            if beats > self.beats && beats <= 3 {
                self.posted.push("haptic:impact-soft".into());
            }
            self.beats = self.beats.max(beats);
        }
    }

    /// Tells the page which act the paper is in and how far through it, and ticks as the paper
    /// passes a resting point.
    fn announce(&mut self) {
        if self.plan.is_empty() {
            return;
        }
        let (p, acts) = (self.place(), self.plan.len());
        // Under a finger the words are those of the act the paper is in. Let go, or played by
        // an arrow, they stay those of the fold being made until it is nearly made, then pass
        // to the next: before the paper has settled, but not while it is still folding (changed
        // half way, the tail was raised under the words for the head).
        let held = self.scroll.as_ref().is_some_and(|s| s.dragging());
        let here = ((p + if held { 0.02 } else { 1.0 - WORDS_AT }).floor().max(0.0) as usize).min(acts);
        // An arrow pressed several times is going several acts on: the words are those of the
        // last act of the run from the first press, and do not start over at each act passed.
        let act = match self.drive {
            Some(goal) if goal > p + 1.0 => (goal as usize).saturating_sub(1).min(acts),
            Some(goal) if goal < p - 1.0 => (goal as usize).min(acts),
            _ => here,
        };
        if self.said == Some(act) {
            return;
        }
        {
            let (title, how) = if act == acts {
                ("Your paper crane", "Done. Drag it to look from every side, or slide back to redo any step.")
            } else {
                let name = match self.plan[act].2 {
                    Act::Turn(step) | Act::Fold(step) => self.scene.as_ref().map_or("", |s| s.crane.steps[step].name),
                    _ => "",
                };
                words(self.plan[act].2, name)
            };
            self.posted.push(format!("step:{act}|{acts}||{title}|{how}"));
            self.writing = true;
            self.written_ms = None;
        }
        self.said = Some(act);
    }

    /// The paginator, as the fold's place: one dot for each resting point, six points across,
    /// eight apart; the one the paper is at is a capsule sixteen wide and dark, and between two
    /// rests the width and the ink pass from one dot to the next with the place. Only the dots
    /// near the place show: they shrink and fade away to each side, and the row slides under
    /// the place, which stays in the middle.
    fn dots(&mut self, scale: f32) {
        let (w, h) = self.size;
        if self.plan.is_empty() || w <= 0.0 || h <= 0.0 {
            return;
        }
        let (p, last) = (self.place(), self.plan.len() as i64);
        let (lo, hi) = ((p.floor() as i64 - 6).max(0), (p.ceil() as i64 + 6).min(last));
        // (width, height, opacity) of each, then where each is centred along the row
        let dots: Vec<(f64, f64, f64)> = (lo..=hi)
            .map(|i| {
                let far = (i as f64 - p).abs();
                let on = (1.0 - far).max(0.0);
                let shown = (1.0 - (far - 2.6) / 2.0).clamp(0.0, 1.0);
                let size = 0.4 + 0.6 * shown;
                ((DOT + (DOT_ON - DOT) * on) * size, DOT * size, (0.26 + 0.74 * on) * shown * self.here)
            })
            .collect();
        let mut x = 0.0;
        let centres: Vec<f64> = dots.iter().map(|d| { let c = x + d.0 / 2.0; x += d.0 + DOT_GAP; c }).collect();
        let at = |i: i64| centres[((i - lo).max(0) as usize).min(centres.len() - 1)];
        let under = at(p.floor() as i64) + (at(p.floor() as i64 + 1) - at(p.floor() as i64)) * (p - p.floor());
        let y = h - self.dots_bottom;
        let grid = |v: f64| (v * f64::from(scale)).round() / f64::from(scale);
        for (&(dw, dh, opacity), &c) in dots.iter().zip(&centres) {
            if opacity <= 0.003 {
                continue;
            }
            let (cx, cy) = (grid(w / 2.0 + c - under), grid(y));
            // (a point of room around the capsule, for its soft edge)
            let (hw, hh) = (dw / 2.0 + 1.0, dh / 2.0 + 1.0);
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let (px, py) = (cx + sx * hw, cy + sy * hh);
                self.vertices.extend_from_slice(&[(px / w * 2.0 - 1.0) as f32, (1.0 - py / h * 2.0) as f32, 0.0, 0.0, 0.0, 1.0, (sx * hw) as f32, (sy * hh) as f32, 0.0, 2.0, (dw / 2.0) as f32, (dh / 2.0) as f32, opacity as f32, 0.0, 1e3, 1e3, 1e3, 1e3]);
            }
        }
    }

    /// Whether the paper rests before an act whose fold makes new creases (they are pencilled
    /// on it, in dashes).
    fn guided(&self) -> bool {
        let Some(scene) = &self.scene else { return false };
        let at = self.place().round() as usize;
        let step = match self.plan.get(at).map(|a| a.2) {
            Some(Act::Turn(step) | Act::Fold(step)) => step,
            _ => return false,
        };
        let to = scene.crane.steps[step].to as f32;
        scene.born.iter().any(|&born| born == to)
    }

    /// Whether a point of the canvas is on the invisible list (the page's lower part).
    fn on_list(&self, y: f32) -> bool {
        f64::from(y) >= self.size.1 - self.insets.1
    }
}

impl Surface for OrigamiCrane {
    fn bind(&mut self, inputs: &[Value], _: Option<f64>) -> Result<(), SurfaceError> {
        let spec = inputs.first().and_then(|v| v.as_str()).unwrap_or("");
        self.lab = !spec.is_empty();
        self.view = if self.lab { parse(spec) } else { View::default() };
        let inset = |i: usize| match inputs.get(i) { Some(Value::Number(n)) => n.max(0.0), _ => 0.0 };
        // The page's arrows: how many times each has been pressed. A press moves the resting
        // point the paper is played to by one, from wherever that point is now. The page only
        // counts presses and never says where to go, so however fast they come, and whatever
        // the list is doing, none is lost and none is answered late.
        let pressed = (inset(1), inset(2));
        if let Some(seen) = self.pressed {
            let by = (pressed.0 - seen.0) - (pressed.1 - seen.1);
            if by != 0.0 {
                let from = self.drive.unwrap_or_else(|| self.place().round());
                self.press(from, by);
            }
        }
        self.pressed = Some(pressed);
        self.insets = (inset(3), inset(4));
        self.dots_bottom = inset(5);
        Ok(())
    }

    fn opaque(&self) -> bool {
        true
    }

    fn wants_input(&self) -> bool {
        true
    }

    fn agent(&mut self, _request: &str) -> Option<String> {
        Some(format!("{{\"at\":{:.3},\"place\":{:.3},\"acts\":{},\"steps\":{}}}", self.view.at, self.place(), self.plan.len(), self.scene.as_ref().map_or(0, |s| s.crane.steps.len())))
    }

    fn messages(&mut self) -> Vec<String> {
        crate::haptic::host(std::mem::take(&mut self.posted))
    }

    fn input(&mut self, event: &InputEvent) {
        if self.lab {
            return;
        }
        match *event {
            InputEvent::Pointer { id, phase, x, y, dx, dy, at_ms, .. } => {
                // the lower part of the page is the list: a drag along it folds the paper
                let on_list = self.on_list(y);
                if let Some(s) = &mut self.scroll {
                    s.input(id, gfx::phase(phase), x, y, at_ms, on_list);
                    if s.dragging() {
                        (self.drive, self.pace) = (None, 0.0);
                    }
                }
                match phase {
                    PointerPhase::Down if !on_list => {
                        // (a finger whose lift never came, taken by the system, is forgotten: with
                        // it still counted, one finger would read as two and turn nothing)
                        if at_ms - self.moved_ms > 2500.0 {
                            self.fingers.clear();
                        }
                        self.fingers.retain(|f| f.0 != id);
                        self.moved_ms = at_ms;
                        self.fingers.push((id, x, y));
                        self.spin = (0.0, 0.0);
                        self.home = false;
                        self.down = Some((at_ms, x, y, self.fingers.len() == 1));
                    }
                    PointerPhase::Move => {
                        let Some(k) = self.fingers.iter().position(|f| f.0 == id) else { return };
                        if let Some(d) = &mut self.down {
                            d.3 &= (x - d.1).hypot(y - d.2) < 8.0;
                        }
                        if self.fingers.len() == 1 {
                            // a drag on the paper turns it: sideways round it, up and down over it
                            // (the paper goes with the finger, as if held: a drag to the right brings
                            // its near side to the right, so the camera goes round the other way)
                            let turn = (-f64::from(dx) * ORBIT, f64::from(dy) * TILT);
                            self.orbit = (self.orbit.0 + turn.0, self.orbit.1 + turn.1);
                            let dt = ((at_ms - self.moved_ms) / 1000.0).clamp(1.0 / 240.0, 0.1);
                            self.spin = (0.6 * self.spin.0 + 0.4 * turn.0 / dt, 0.6 * self.spin.1 + 0.4 * turn.1 / dt);
                        } else if self.fingers.len() == 2 {
                            // two fingers bring it closer and farther
                            let other = self.fingers[1 - k];
                            let (was, is) = ((self.fingers[k].1 - other.1).hypot(self.fingers[k].2 - other.2), (x - other.1).hypot(y - other.2));
                            if was > 1.0 && is > 1.0 {
                                self.zoom = (self.zoom * f64::from(is / was)).clamp(ZOOMS.0, ZOOMS.1);
                            }
                        }
                        self.fingers[k] = (id, x, y);
                        self.moved_ms = at_ms;
                    }
                    PointerPhase::Up | PointerPhase::Cancel => {
                        let Some(k) = self.fingers.iter().position(|f| f.0 == id) else { return };
                        self.fingers.remove(k);
                        // a finger that rested before it left lets go of a paper that is still
                        if at_ms - self.moved_ms > 90.0 || !self.fingers.is_empty() {
                            self.spin = (0.0, 0.0);
                        }
                        if let (PointerPhase::Up, Some((since, x0, y0, true))) = (phase, self.down.take()) {
                            if at_ms - since < 280.0 {
                                // a second tap in the same place: the camera goes home
                                match self.tap {
                                    Some((then, tx, ty)) if at_ms - then < 340.0 && (x0 - tx).hypot(y0 - ty) < 36.0 => {
                                        self.tap = None;
                                        self.home = true;
                                        self.spin = (0.0, 0.0);
                                        self.posted.push("haptic:impact-light".into());
                                    }
                                    _ => self.tap = Some((at_ms, x0, y0)),
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            InputEvent::Wheel { dx, dy, ctrl_key, at_ms, .. } => {
                if ctrl_key {
                    // a pinch on a trackpad
                    self.zoom = (self.zoom * (-f64::from(dy) * 0.01).exp()).clamp(ZOOMS.0, ZOOMS.1);
                    self.home = false;
                } else if let Some(s) = &mut self.scroll {
                    // a wheel folds the paper, and left alone it goes on to the nearest rest
                    let d = if dx.abs() > dy.abs() { dx } else { dy };
                    if !s.dragging() {
                        s.set_offset((s.offset + f64::from(d) * 0.8).clamp(0.0, s.max));
                        self.drive = None;
                        self.wheel_ms = Some(at_ms);
                    }
                }
            }
            InputEvent::Key { ref code, down: true, .. } => {
                let by = match code.as_str() { "ArrowRight" | "ArrowDown" | "Space" => 1.0, "ArrowLeft" | "ArrowUp" => -1.0, _ => return };
                let from = self.drive.unwrap_or_else(|| self.place().round());
                self.press(from, by);
            }
            _ => {}
        }
    }

    fn render(&mut self, frame: &Frame, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, format: wgpu::TextureFormat) -> bool {
        let size = frame.pixels();
        if self.gpu.as_ref().map(|g| (g.format, g.generation, g.size)) != Some((format, frame.shader_generation, size)) {
            self.gpu = Some(build(device, format, frame.shader_generation, size));
        }
        self.scene.get_or_insert_with(|| Scene::new(BAKE));
        let mut moving = false;
        self.size = (f64::from(frame.width), f64::from(frame.height));
        if !self.lab {
            self.ensure();
            let dt = self.stepped_ms.map_or(0.0, |t| ((frame.now_ms - t) / 1000.0).clamp(0.0, 0.05));
            self.stepped_ms = Some(frame.now_ms);
            moving = self.scroll.as_mut().is_some_and(|s| s.step(frame.now_ms));
            let held = self.scroll.as_ref().is_some_and(|s| s.moving());
            // a wheel left alone for a moment: on to the nearest resting point
            if let Some(since) = self.wheel_ms {
                moving = true;
                if frame.now_ms - since > 160.0 {
                    self.wheel_ms = None;
                    self.drive = Some(self.place().round());
                }
            }
            if !held {
                moving |= self.play(dt);
            }
            moving |= self.scroll.as_ref().is_some_and(|s| s.moving());
            self.at = self.at_of(self.place());
            self.announce();
            // the page writes an act's words out over a moment, then is told it may put the
            // pen down (it drops what it only needed while writing)
            if self.writing {
                let since = *self.written_ms.get_or_insert(frame.now_ms);
                moving = true;
                if frame.now_ms - since > WRITE_MS {
                    self.writing = false;
                    self.posted.push("written".into());
                }
            }
            // the camera feels the fold: a spring, a little underdamped, after the paper's speed
            let place = self.place();
            let speed = if dt > 0.0 { ((place - self.drawn.unwrap_or(place)) / dt).clamp(-1.6, 1.6) } else { 0.0 };
            self.drawn = Some(place);
            let pieces = (dt * 240.0).ceil().max(1.0);
            for _ in 0..pieces as usize {
                let h = dt / pieces;
                self.sway.1 += (FOLLOW.0 * FOLLOW.0 * (speed - self.sway.0) - 2.0 * FOLLOW.1 * FOLLOW.0 * self.sway.1) * h;
                self.sway.0 += self.sway.1 * h;
            }
            if speed == 0.0 && self.sway.0.abs() < 2e-3 && self.sway.1.abs() < 2e-2 {
                self.sway = (0.0, 0.0);
            } else {
                moving = true;
            }
            // the fold to make is drawn in dashes that walk along it: while one shows, the
            // surface keeps drawing
            if !moving && self.guided() {
                moving = true;
            }
            // the page hears which resting point the paper is at or on its way to (it dims an
            // arrow that has nowhere left to go)
            let rest = self.drive.unwrap_or_else(|| self.place().round()).max(0.0) as usize;
            if self.told != Some(rest) {
                self.told = Some(rest);
                self.posted.push(format!("rest:{rest}"));
            }
            // the camera: it coasts after a drag lets go, and a double tap takes it home
            if self.fingers.is_empty() {
                if self.home {
                    let k = (-dt * 7.0).exp();
                    self.orbit = (self.orbit.0 * k, self.orbit.1 * k);
                    self.zoom = 1.0 + (self.zoom - 1.0) * k;
                    self.home = self.orbit.0.abs() + self.orbit.1.abs() + (self.zoom - 1.0).abs() * 100.0 > 0.05;
                    if !self.home {
                        (self.orbit, self.zoom) = ((0.0, 0.0), 1.0);
                    }
                    moving = true;
                } else if self.spin.0.abs() + self.spin.1.abs() > 1.0 {
                    self.orbit = (self.orbit.0 + self.spin.0 * dt, self.orbit.1 + self.spin.1 * dt);
                    let k = (-dt * COAST).exp();
                    self.spin = (self.spin.0 * k, self.spin.1 * k);
                    moving = true;
                }
            }
            // how far the crane has left the table, and where its wings are in their beat
            let acts = self.plan.len() as f64;
            let off = (self.place() - (acts - 1.0)).clamp(0.0, 1.0);
            self.fly = off * off * (3.0 - 2.0 * off);
            if self.fly > 0.0 {
                self.beat += dt / BEAT_S;
                moving = true;
            } else {
                self.beat = 0.0;
            }
            self.feel(frame.now_ms);
            // (in the air it can be seen from under: the camera may come down past level)
            self.orbit.1 = self.orbit.1.clamp(PITCHES.0 - 16.0 * self.fly - PITCH, PITCHES.1 - PITCH);
            if !moving {
                self.stepped_ms = None;
            }
            // the paper arrives: it comes down onto the table as the camera closes in and comes round,
            // most of the way in the first fifth of the time (the curve of cubic-bezier(0.19, 1, 0.22, 1))
            let age = (frame.now_ms - *self.born_ms.get_or_insert(frame.now_ms)) / ARRIVE_MS;
            let here = if age >= 1.0 { 1.0 } else { 1.0 - (2.0f64).powf(-10.0 * age.max(0.0)) };
            moving |= age < 1.0;
            self.here = here;
            self.view = View { at: self.at, yaw: 20.0 + self.orbit.0 - 22.0 * (1.0 - here) + LEAN * self.sway.0, pitch: PITCH + self.orbit.1 + 10.0 * (1.0 - here), zoom: (0.82 + 0.18 * here) * self.zoom * (1.0 - DRAW * self.sway.0.abs().min(1.5)), lift: 0.9 * (1.0 - here), auto: false, ..View::default() };
        }
        let scene = self.scene.as_mut().unwrap();
        let steps = scene.crane.steps.len() as f64;
        let mut view = self.view;
        if view.auto {
            // each step folds in 1.6 s and rests 0.5 s; the whole tour loops
            let start = *self.started.get_or_insert(frame.now_ms);
            let beat = (frame.now_ms - start) / 2100.0;
            let whole = beat.rem_euclid(steps + 1.5);
            view.at = if whole >= steps { steps } else { whole.floor() + ((whole - whole.floor()) / (1600.0 / 2100.0)).min(1.0) };
        }
        // as the crane stands up the camera comes down and round to three quarters, where both
        // wings and the neck show
        let up = stood((view.at - (steps - 1.0)).max(0.0));
        view.yaw += 25.0 * up;
        view.pitch = (view.pitch + 7.0 * up).min(PITCHES.1.max(view.pitch));
        let clock = if view.live > 0 {
            // the paper folds itself, one step after another, then starts again
            let live = self.live.get_or_insert_with(|| Live::new(0.16, Params::default()));
            match self.rested_ms {
                Some(since) if frame.now_ms - since > 600.0 => {
                    self.rested_ms = None;
                    if live.step + 1 < view.live.min(live.crane.steps.len()) {
                        let next = live.step + 1;
                        live.begin(next);
                    } else {
                        *live = Live::new(0.16, Params::default());
                    }
                }
                Some(_) => {}
                None => {
                    if live.tick(1.0 / 60.0) {
                        self.rested_ms = Some(frame.now_ms);
                    }
                }
            }
            live.vertices(&mut self.vertices);
            view.yaw = if live.turned { 160.0 } else { 20.0 };
            view.zoom *= 0.6;
            1e3
        } else {
            // the flight: the wings rise slowly and come down a little faster, and the body
            // rides each beat, highest just after the wings have come down
            let turn = self.beat * std::f64::consts::TAU;
            let stroke = (turn + 0.35 * turn.sin()).sin();
            scene.flap = self.fly * if stroke < 0.0 { -stroke * BEAT.0 } else { stroke * BEAT.1 };
            let lift = view.lift + self.fly * (HOVER + RIDE * (turn - 1.1).sin());
            self.aloft = lift;
            scene.vertices(view.at, view.gap, lift as f32, &mut self.vertices)
        };
        let fit = scene.fit;
        let paper = (self.vertices.len() / STRIDE) as u32;
        let (centre, reach) = bounds(&self.vertices);
        // the table, just under the paper
        let (far, under) = (150.0, -0.012);
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            self.vertices.extend_from_slice(&[centre[0] + x * far, centre[1] + y * far, under, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1e3, 1e3, 1e3, 1e3, 1e3, 1e3, 1e3, 1e3]);
        }
        // the shade under the layers' edges: over the paper and the table, and not in the light's view
        if view.live == 0 {
            self.vertices.extend_from_slice(&scene.rim);
        }
        // the paginator, over everything
        if !self.lab {
            self.dots(frame.scale);
        }
        let gpu = self.gpu.as_mut().unwrap();
        let bytes: &[u8] = bytes_of(&self.vertices);
        if gpu.capacity < bytes.len() as u64 {
            gpu.capacity = (bytes.len() as u64).next_power_of_two();
            gpu.mesh = device.create_buffer(&wgpu::BufferDescriptor { label: Some("origami crane mesh"), size: gpu.capacity, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
        }
        queue.write_buffer(&gpu.mesh, 0, bytes);
        let aspect = size.0 as f32 / size.1 as f32;
        // the paper sits in the middle of what the page leaves free
        let shift = if self.lab || self.size.1 <= 0.0 { 0.0 } else { ((self.insets.1 - self.insets.0) / self.size.1) as f32 };
        let (m, eye) = camera(&view, fit.0, fit.1, aspect, shift);
        let light = unit3([-0.52, -0.30, 0.80]);
        // (paper in the air throws its shadow further along the light: the light's view reaches the table)
        let (l, span) = sun(light, centre, reach, (self.aloft.max(0.0) as f32) / light[2]);
        let srgb = gfx::srgb_flag(format);
        let u = Uniforms {
            m0: m[0],
            m1: m[1],
            m2: m[2],
            m3: m[3],
            l0: l[0],
            l1: l[1],
            l2: l[2],
            eye: [eye[0], eye[1], eye[2], ((frame.now_ms / 1000.0) % 600.0) as f32],
            light: [light[0], light[1], light[2], view.debug],
            canvas: [size.0 as f32, size.1 as f32, frame.scale, srgb],
            shadow: [SHADOW as f32, span[1], span[0], clock],
            focus: [fit.0[0], fit.0[1], fit.0[2], fit.1],
        };
        queue.write_buffer(&gpu.uniforms, 0, &u.bytes());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("origami crane shadow"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &gpu.shadow, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&gpu.shadow_pipeline);
        pass.set_bind_group(0, &gpu.shadow_bind, &[]);
        pass.set_vertex_buffer(0, gpu.mesh.slice(0..bytes.len() as u64));
        pass.draw(0..paper, 0..1);
        drop(pass);
        // above the table's far edge: the sheet's own white
        let haze = if srgb > 0.5 { 0.88 } else { 0.945 };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("origami crane"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &gpu.color,
                resolve_target: Some(target),
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: haze, g: haze, b: haze, a: 1.0 }), store: wgpu::StoreOp::Discard },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &gpu.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }), stencil_ops: None }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, &gpu.bind, &[]);
        pass.set_vertex_buffer(0, gpu.mesh.slice(0..bytes.len() as u64));
        pass.draw(0..paper + 6, 0..1);
        pass.set_pipeline(&gpu.overlay);
        pass.draw(paper + 6..(self.vertices.len() / STRIDE) as u32, 0..1);
        drop(pass);
        view.auto || moving || view.live > 0
    }
}

fn unit3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-9);
    [v[0] / l, v[1] / l, v[2] / l]
}

/// The light's orthographic view of the paper (three rows: clip x, clip y, depth 0..1), and
/// the world width and depth it spans.
fn sun(light: [f32; 3], centre: [f32; 3], reach: f32, below: f32) -> ([[f32; 4]; 3], [f32; 2]) {
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let r = unit3(cross([0.0, 0.0, 1.0], light));
    let up = cross(light, r);
    // held still against the paper's motion: the size in steps of a quarter octave and the
    // centre on the texel grid, or the texels slide over the paper every frame and the edges
    // of its layers shimmer
    let reach = 2f32.powf((reach.max(1e-3).log2() * 4.0).ceil() / 4.0);
    let (half, deep) = (reach * 1.08, reach * 1.6 + below);
    let texel = 2.0 * half / SHADOW as f32;
    let snap = |axis: [f32; 3]| {
        let at = dot(axis, centre);
        ((at / texel).round() * texel - at, axis)
    };
    let ((dr, r), (du, up)) = (snap(r), snap(up));
    let centre = [centre[0] + dr * r[0] + du * up[0], centre[1] + dr * r[1] + du * up[1], centre[2] + dr * r[2] + du * up[2]];
    let row = |axis: [f32; 3], scale: f32, shift: f32| [axis[0] * scale, axis[1] * scale, axis[2] * scale, shift - dot(axis, centre) * scale];
    let away = [-light[0], -light[1], -light[2]];
    ([row(r, 1.0 / half, 0.0), row(up, 1.0 / half, 0.0), row(away, 0.5 / deep, 0.5)], [2.0 * half, 2.0 * deep])
}

/// The centre of the mesh's box and the farthest vertex from it.
fn bounds(vertices: &[f32]) -> ([f32; 3], f32) {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in vertices.chunks_exact(STRIDE) {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    }
    let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
    let reach = vertices.chunks_exact(STRIDE).map(|v| ((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2) + (v[2] - c[2]).powi(2)).sqrt()).fold(0.0, f32::max);
    (c, reach.max(1e-3))
}

fn bytes_of(v: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding and any bit pattern of it is a valid sequence of bytes.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast::<u8>(), std::mem::size_of_val(v)) }
}

fn build(device: &wgpu::Device, format: wgpu::TextureFormat, generation: u32, size: (u32, u32)) -> Gpu {
    let shader = device.create_shader_module(module());
    let layout = device.create_bind_group_layout(&GROUP_0);
    let uniforms = device.create_buffer(&wgpu::BufferDescriptor { label: Some("origami crane uniforms"), size: Uniforms::SIZE as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    let shadow = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("origami crane shadow"),
            size: wgpu::Extent3d { width: SHADOW, height: SHADOW, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default());
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("origami crane"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry { binding: U.binding, resource: uniforms.as_entire_binding() }, wgpu::BindGroupEntry { binding: SHADOW_MAP.binding, resource: wgpu::BindingResource::TextureView(&shadow) }],
    });
    let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
    let shadow_shader = device.create_shader_module(caster::module());
    let shadow_layout = device.create_bind_group_layout(&caster::GROUP_0);
    let shadow_bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("origami crane shadow"), layout: &shadow_layout, entries: &[wgpu::BindGroupEntry { binding: caster::U.binding, resource: uniforms.as_entire_binding() }] });
    let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("origami crane shadow"),
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("origami crane shadow"), bind_group_layouts: &[Some(&shadow_layout)], immediate_size: 0 })),
        vertex: wgpu::VertexState {
            module: &shadow_shader,
            entry_point: Some(caster::entry::VS),
            buffers: &[Some(wgpu::VertexBufferLayout { array_stride: (STRIDE * 4) as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes[..1] })],
            compilation_options: Default::default(),
        },
        fragment: None,
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Less),
            stencil: Default::default(),
            bias: wgpu::DepthBiasState { constant: 2, slope_scale: 1.5, clamp: 0.0 },
        }),
        multisample: Default::default(),
        multiview_mask: None,
        cache: None,
    });
    // (twice: the paper and the table write their depth; what is drawn over them, the shade
    // under the layers' edges and the paginator, is tested against it and leaves it alone, so
    // one clear strip cannot hide the next)
    let make = |write: bool| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("origami crane"),
        layout: Some(&device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("origami crane"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 })),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some(entry::VS),
            buffers: &[Some(wgpu::VertexBufferLayout { array_stride: (STRIDE * 4) as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(entry::FS), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })], compilation_options: Default::default() }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(write), depth_compare: Some(wgpu::CompareFunction::Less), stencil: Default::default(), bias: Default::default() }),
        multisample: wgpu::MultisampleState { count: SAMPLES, mask: !0, alpha_to_coverage_enabled: false },
        multiview_mask: None,
        cache: None,
    });
    let (pipeline, overlay) = (make(true), make(false));
    let layer = |label: &str, format: wgpu::TextureFormat| {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default())
    };
    let capacity = 1 << 16;
    let mesh = device.create_buffer(&wgpu::BufferDescriptor { label: Some("origami crane mesh"), size: capacity, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
    Gpu { format, generation, size, pipeline, overlay, uniforms, bind, mesh, capacity, color: layer("origami crane colour", format), depth: layer("origami crane depth", DEPTH), shadow, shadow_pipeline, shadow_bind }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crane with its scene, as after its first frame.
    fn crane() -> OrigamiCrane {
        let mut c = OrigamiCrane { scene: Some(Scene::new(BAKE)), size: (402.0, 874.0), ..Default::default() };
        c.ensure();
        c.feel(0.0);
        c
    }

    /// Plays until the paper rests, and returns what was felt on the way.
    fn settle(c: &mut OrigamiCrane) -> Vec<String> {
        let mut now = 0.0;
        for _ in 0..3000 {
            now += 1000.0 / 60.0;
            let moving = c.play(1.0 / 60.0);
            c.feel(now);
            if !moving {
                break;
            }
        }
        std::mem::take(&mut c.posted)
    }

    #[test]
    fn a_press_ticks_and_the_fold_lands_once() {
        let mut c = crane();
        c.press(0.0, 1.0);
        assert_eq!(settle(&mut c), ["haptic:tick", "haptic:impact-light"]);
        assert!((c.place() - 1.0).abs() < 1e-9);
        // opening the paper flat again lands softly
        c.press(1.0, 1.0);
        assert_eq!(settle(&mut c), ["haptic:tick", "haptic:impact-soft"]);
    }

    #[test]
    fn a_run_of_presses_lands_once_at_its_end() {
        let mut c = crane();
        for k in 0..5 {
            c.press(f64::from(k), 1.0);
        }
        let felt = settle(&mut c);
        assert_eq!(felt.iter().filter(|m| m.as_str() == "haptic:tick").count(), 5);
        assert_eq!(felt.iter().filter(|m| m.starts_with("haptic:impact")).count(), 1, "{felt:?}");
        assert!((c.place() - 5.0).abs() < 1e-9);
    }

    #[test]
    fn a_press_with_nowhere_to_go_is_a_hard_stop() {
        let mut c = crane();
        c.press(0.0, -1.0);
        assert_eq!(settle(&mut c), ["haptic:limit"]);
    }

    #[test]
    fn a_fold_undone_is_soft_and_the_last_fold_is_a_success() {
        let mut c = crane();
        let acts = c.plan.len();
        // to the finished crane (the act before the flight)
        c.scroll.as_mut().unwrap().set_offset((acts as f64 - 2.0) * STOP);
        c.feel(0.0);
        c.posted.clear();
        c.press(acts as f64 - 2.0, 1.0);
        assert_eq!(settle(&mut c), ["haptic:tick", "haptic:success"]);
        c.press(acts as f64 - 1.0, -1.0);
        assert_eq!(settle(&mut c), ["haptic:tick", "haptic:impact-soft"]);
    }
}
