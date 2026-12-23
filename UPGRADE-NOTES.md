# Upgrade to Exact cc6cd760 (2026-12-23), from 1fe690b4

2,905 upstream commits. cc6cd760 (2026-12-22, "Send a byte range from an app file with exactBodyFrom") is the tip of
`exact2-release`, 109 commits past the tag `exact2-final`: the last Exact 2 there is. Upstream's `main` is Exact 3,
another framework, and moving to it is a decision of its own. `exact.mjs` and `.site/exact.mjs` name the new checkout
(`~/.exact/exact2/cc6cd760...`, a worktree of the same object store). Rust goes to 1.100.1 with `llvm-tools`
(`rust-toolchain.toml`), `.cargo/config.toml` lets the web's nightly read `[lints.cargo]`, `apple/` builds with
upstream's `exact-update-trust-gate`; `update` and `lock` did the rest. The site's side of it is
`.site/docs/decisions.md` D30.

## What changed for us

- **Safe areas on iOS**: `-exact-safe-area` is gone, `-exact-safe-area-ignore` takes its place (the full-screen routes
  say `container`, the atlas `container top`). New as well: a Contract `scroll` that reaches the status bar or the home
  indicator is inset by them whatever its route ignores, and one that ends exactly at the safe area's edge is stretched
  to the screen's. Seven demos pad their own content, so their list began 62 pt too low and scrolled 34 pt too far:
  their scrollers say `-exact-safe-area-ignore="container"` too (add-to-cart, airbnb-flip-interaction,
  expandable-mini-player, scroll-progress, shared-transitions, stacked-list, telegram-theme-switch), and
  animated-indicator-list, whose list ends at the safe area, `-exact-safe-area-reach="none"`. The web writes no CSS for
  either: only a look on iOS shows it.
- **The keyboard's policy is a literal**: the web's build refuses a computed `interactive-widget`, so the root says
  `overlays-content` for every screen, and the atlas, the only one that ended above the keys, now does so itself
  (`keys=host.keyboardHeight`). `.site/tools/compose.ts` takes the policy out of the framed app's page: a browser's
  keyboard behaves there as before.
- **A canvas must not pass more arguments than its surface registers** (f5da9e75b): the extra ones used to go through,
  now the surface is never bound and stays blank, and neither compiler says so. Seven surfaces registered too few
  (family_number, github_contributions, gl_transitions, origami_crane, selectable_grid_list, staggered_card_number,
  timer); `gpu/tests/surface_arguments.rs` holds the registry to every `surface=name(…)` in the app.
- **After a tap on a glass button no pan began on that screen again** (upstream 48fdabb1a, 2026-12-02): tap ⓘ, close the
  sheet, and the demo could no longer be pulled down to close it, only the X did. Exact's own observer ignored the touch
  and so never ended, and UIKit resets a touch's recognizers only together. A local patch of two lines,
  `.parity/exact-issues/pointer-ignore.patch`; the cause and how it was read are in `pointer-ignore.md`.
- **The Apple radius patch stays** (`radius-reduced.patch`): `Surface.swift` still lacks it; re-applied as is. A fresh
  checkout needs both patches before an iOS build.
- **Text on iOS sits up to 1 pt higher or lower** (e1d6fbcbc, expo/exact#2946): a `normal` line height is now the face's
  own, as UIKit's. Old to new: 12 px 15 to 14, 13 px 16 to 15, 14 px 17 to 16, 16 px 18 to 19, 19 px 22 to 23, 20 px 23
  to 24, 24 px 28 to 29, 28 px 33 to 34, 40 px 47 to 48, 48 px 56 to 58; with a line height given, the baseline of
  15/20, 13/18 and 34/41 moves up by 1, 16/21 and 14/18 stay. Accepted: it is what UIKit draws.
- **Bundled fonts on the web have their content's hash in the name**: `modules/web/index.js` looks a face up by its
  file's name and found none, so Staggered Card Number's digits were in the system's font. It takes both names now, and
  `.site/tools/parity/bundled-fonts.ts` (CI) opens every demo with such a view.
- **Three demos' tests did not describe the demos** (clerk-toast, split-button, fractal-glass) and failed on the old
  Exact too: corrected.

## Checked, against main (1fe690b4) under the same conditions

Both sides built here: the Demos app's Release build for the iPhone 17 simulator (iOS 27.0; one installed over the
other), and the site composed with its demos artifact, served locally (`tools/serve.ts`).

- **iOS, the app**: 0 errors, 42 warnings from the contract compiler. All 110 demos opened by address and photographed
  on both builds, then walked from the launcher; the search, the Inspiration sheet, the atlas, the icon menu (Share,
  View Code), the links and Back; 84 cold starts in a row, the last 18 with the gesture's patch: none bad. The pull to
  close on 42 demos, after a tap on a glass button too: as on main, where `add-to-cart` and `expandable-mini-player` do
  not close by a pull that starts mid-screen either. What differs is the text's height, above.
- **iOS, the start**, launch screen to the launcher's first frame, in two rounds of three: 2.30, 2.20, 2.17 and 2.13,
  3.93, 2.00 s (main 2.17, 1.93, 3.63 and 2.07, 4.40, 3.80 s; the machine was busy). The first commit takes 99.5 ms
  (main 111.5), the first eight seconds 4.0 and 4.2 s of CPU (main 4.6 and 5.0), and the app holds 407 and 427 MB then
  (main 399 and 395).
- **iOS, at rest**: Sphere Waves 8.2 % of a core (main 9.1), Chessboard 9.0 (10.9), Sudoku 0.1 (0.1), the launcher after
  a minute about 0.1 on both.
- **The demos' own tests**: every Contract test, on the web host, passes. `cargo test -p demos-gpu --release`: 367
  passed, 3 failed (`notion_qrcode` twice, `steddy_graph_interaction`), the same three as on main.
- **The site** (Chrome): all 169 pages and the 110 demos in the framed phone compared, then links, navigation, sign-in,
  motion, hover, reveal, states and every `tools/parity/sim-*.ts`: as on main, or explained in D30. `head-diff`,
  `requests.ts` (Chrome and WebKit), `bundled-fonts.ts`, `tools/lint.sh contract | ts | generated`: pass.
- **The app's page on the web** is 504 KB of HTML, 82 KB compressed (main 477 and 77): Exact writes more of the first
  screen into it.

Not checked: the demos' tests on iOS (no room on the disk for their runner); a physical iPhone; the Mac build (`bun
exact.mjs dev --mac`), which no earlier upgrade checked either.

# Upgrade to Exact 1fe690b4 (2026-11-28), from 4e87aee1

27 upstream commits (main at 1fe690b4, "A list is live by the report that confirms its settled rows"). The reason is
ae34e8b6a (expo/exact#2131, our report): /apps' ghost waited for 12 shaders fetched one after another (~180 ms each on
reactiive.io from Italy, 0.93 -> 3.06 s, first frame at 3.28 s). `exact.mjs` and `.site/exact.mjs` name the new checkout
(`~/.exact/exact2/1fe690b4...`, a worktree of the same object store, its `target`, `node_modules` and the Hermes
installer's `target` APFS clones of 4e87aee1's; `cargo fetch --locked` once, for gif/image-webp). `update` and `lock`
changed nothing else, for the app and the site.

## What changed for us

- **Shaders load in parallel, GPU loads retry** (ae34e8b6a): `loadShaders` is a `Promise.all`; the glue, gpu.js, the wasm
  and every shader are retried on a network error or a 5xx (0.25, 0.5, 1 s), the glue imported again under a fresh URL,
  and a boot whose retries are spent tries again on `online`. gpu-glue.js is one module with no static imports.
- **The site's GPU guard keeps only `data-gpu`** (`.site/web/gpu-guard.js`, written into both heads by
  `bun .site/tools/head.ts`, `--check` passes). Its fetch retries and glue re-imports would stack on Exact's (up to 16
  tries per request), and its reload on a transient "no device" no longer fires (a transient failure now ends with
  `recovery.status` "failed"). `data-gpu`: "none" without `navigator.gpu` or an adapter, "failed" for a permanent
  failure, a glue that never registered (`exact.gpuFailedPermanent`, a journal `gpu:` line) or a boot whose retries
  are spent; removed again when `gpuMs` arrives (a later `online`). `head.ts` finds the old or the new guard.
- **/apps preloads its GPU module** (`.site/tools/gpu-preloads.ts`, in `bun run build`): with the shaders parallel,
  the ghost still waited for four round trips after the runtime's boot (glue, gpu.js, wasm, shaders). An inline script
  on /apps only adds low-priority modulepreloads (glue, gpu.js) and fetch preloads (wasm, 12 shaders) after Exact's own,
  only where `navigator.gpu` exists (a browser without WebGPU never loads the module). Each is used once (one request
  per file). Other pages: unchanged.
- **The press-timing compose patch is gone** (`.site/tools/demos-web/patches.ts`): 3acfeab43 (expo/exact#2127)
  ignores CSS-wide keywords in input-glue.js. Proved on the composed build: 45 presses on Pomodoro Timer's press
  nodes with `--exact-press-timing: unset` forced, 0 exceptions.
- **The Demos app's shader bundle answers the new fetches** (`app.json` head, `tools/web-perf.md`): its fetch wrapper
  served `shaders/<name>.wgsl` from `assets/demos-gpu-images/chunks/shaders.wgsl` only for a fetch with no init, and
  the new `fetchText` passes `{ signal }`. Found by the regression check: every demo load fetched all 55 shaders one by
  one (GPU ready 1.87 -> 2.31 s for Sphere Waves with 90 ms per request). The wrapper now also takes an init with only a
  signal (an aborted one falls through to the real fetch). With it, 0 shader requests, and GPU ready, navigation to
  `data-gpu-ms`, median of 4, cold, 90 ms per request: Sphere Waves 1.88 -> 1.29 s, Chessboard 1.88 -> 1.30 s (gpu.js
  is no longer behind the glue's static imports); without added latency 0.29-0.30 s on both.
- **The Apple radius patch stays** (`.parity/exact-issues/radius-reduced.patch`): neither `Surface.swift` nor
  `BorderPaint.swift` changed upstream; re-applied to the new checkout as is.

## /apps first GPU frame (headed Chrome, local composed builds, Chrome adding 90 ms per request; median of 3)

| | main (4e87aee1) | this upgrade, no preload | this upgrade |
|---|---|---|---|
| cold cache | 2.38 s | 1.19 s | 0.85 s |
| warm cache | 2.07 s | 0.98 s | 0.63 s |

Without added latency: cold 0.48 -> 0.36-0.52 s, warm 0.49 -> 0.34 s. reactiive.io today (faster than the 180 ms
per shader measured earlier): cold 1.36 s, warm 0.97 s. The cost: on a cold cache with added latency the runtime's
boot moved 0.37 -> 0.51-0.56 s (the local server is HTTP/1.1: 6 connections shared with the preloads); without
latency, and warm, no change.

## Checked, against main (4e87aee1) under the same conditions

Both sides built here: the Demos app's Release build for the iPhone 17 simulator (D3D786DE, iOS 27.0; both run on it),
and the site composed with its demos artifact, served locally (`tools/serve.ts`, main on :4311, this upgrade on :4310).

- Demos app: `contract build app.contract --errors-only` 0 errors; iOS Release build (cargo 275 s, swift 49 s cold for
  main); every one of the 109 demos opened by `demos-exact://demo/<slug>`, its first frame captured, one swipe, closed:
  no crash on either build, same frames (3 first captures caught the launcher or the previous demo, a deep link landing
  late; re-run on both: identical). Idle CPU past the warm-up: home 0.07 % on both (#174 holds); Sphere Waves 15.1 /
  15.7 %, Chessboard 14.7 / 12.3 %, Sudoku 0.3 / 0.1 % (main / this).
- Demos web app (/demos/app/demo/<slug>, headed Chrome, 390x844): 109 demos, same first frames, 0 page exceptions on
  either; the only console errors are the audio player's two 404s (its gitignored track and cover), on both.
- Site: head parity 174/174 against live; links 707/707 + 389 legacy (main 692: the 15 more are the preloaded GPU
  files); sim-history, sim-read, sim-goto, mouse-scroll, composable-text, height-spring pass; sim-statusbar 3/3. On main,
  mouse-scroll failed one check once ("a launcher drag released outside the phone settles on a page"), with three
  other Chrome runs going at once; this upgrade passed it.
- GPU faults (headless Chrome, CDP `Fetch.failRequest` once and twice): on /apps, the glue, gpu.js, the wasm and a
  shader each failed: the ghost draws, no reload, nothing journaled. Main reloads the page when gpu.js fails (the old
  guard), twice for two failures. /demos/app/demo/sphere-waves: the glue, the wasm, and the shaders bundle (once, and twice: then each shader is
  fetched on its own) failed: the GPU comes up on both; a capture 9 s in sometimes still shows no sphere when the load
  took the slow path, on both builds alike. Device loss (`Browser.crashGpuProcess`): /apps recovers and draws on both. A demo opened directly at
  /demos/app/demo/<slug> (Sphere Waves, Chessboard) reports "recovered" but stays blank in headless Chrome after the
  crash on both builds: not from this upgrade, not looked into further.
- Not checked: a Vercel preview timeline (the preview sits behind Vercel's login); the Debug iOS build (the disk had
  2-9 GB free; the Release build covers the native compile).

# Upgrade to Exact 4e87aee1 (2026-11-28), from d885904c

264 upstream commits (main at 4e87aee1, "Sample the session's update from the session view on iOS (#2121)").
`exact.mjs` and `.site/exact.mjs` name the new checkout (`~/.exact/exact2/4e87aee1...`, a worktree of the d885904c
checkout's object store, its `target`, `node_modules` and the Hermes installer's `target` APFS clones);
`bun exact.mjs update` changed nothing else; `bun exact.mjs lock` adds `ring` to `exact-js`'s dependencies.

## What broke, and the fixes

- **exact-gpu's `Surface::device_lost` returns a bool** (a63357bec, expo/exact#2086, our report): `false`, the
  default, has the module drop the surface and build a fresh one from its factory on the replacement device (replaying
  its configuration and last bind: a demo's own state, a game under way, starts again); `true` keeps the instance. The
  site's ten surfaces drop every handle of the lost device and say `true`. `.site/gpu/src/device_loss_tests.rs` draws
  six of them on one device, loses it, draws on a second and compares with a fresh surface: the two the site registers
  (`site` and `ghost`, /apps; new here) and journey's row and floor, arena and hero; aura, level_board, mascot and wave
  are checked by reading only (none is registered). The Demos app's bytes wrapper (`gpu/src/bytes.rs`) forwards its
  inner surface's answer, and no demo overrides it, so every demo surface is rebuilt; it also forwards the new
  `set_waker`. That is what fixes Sentry REACTIIVE-PROD-6F (Sphere Waves' "sphere waves uniforms" buffer used
  with the replacement device): the old surface and its buffer are gone. The Demos app's Contract build has 0 errors;
  the site needed nothing else.
- **#170's reload on a lost device is gone**: #172 moved it into `.site/web/gpu-guard.js` (written into both heads by
  `bun .site/tools/head.ts`); only its `d.lost` branch is removed, the rest of the guard (fetch and glue-import
  retries, the reload on a non-adapter "no device", `data-gpu`) stays. Checked in headless Chrome with a real GPU process
  crash (CDP `Browser.crashGpuProcess`) under an open Sphere Waves in the framed app at /demos/sphere-waves, the guard
  disabled: the device is replaced, the demo keeps drawing and animating, Chessboard, Fractal Glass and Sphere Waves
  open after it, 0 device errors, no reload; the site's /apps ghost recovers the same way. The same test on the
  d885904c build (reactiive.io) crashes the frame's renderer. Kept, the guard would reload on every loss and throw
  that recovery away; where recovery cannot help (Chrome turns WebGPU off after repeated GPU crashes, "no adapter"),
  a reload cannot either. What changes: past upstream's limit (`RECOVERY_LIMIT`, 5 tries with backoff; "no adapter"
  at once) the web host hides the GPU canvases (`host/web/gpu-glue.js` `terminalRecovery`) and does not reload, where
  the guard reloaded up to twice a minute.
- **The site's `CSS` stand-in is gone** (`.site/app.ts`): 5c1f45735 (expo/exact#1926, our report) gives the build-time
  prerender a `CSS` global and guards the runtime's calls. The site builds without it.
- **The local Apple patch** (`.parity/exact-issues/radius-reduced.patch`): still not upstream (neither `Surface.swift`
  nor `BorderPaint.swift` changed); applies as is, re-applied to the new checkout.
- **Site patches to the Demos web artifact**: all five still apply; they patch the Demos app's own web module
  (`modules/index.js`), not Exact, so no upgrade retires them.

## Checked (site composed with the new demos artifact, served locally)

head parity with live 173/173; links 691/691 + 389 legacy; sim-history, sim-read, sim-goto, mouse-scroll,
composable-text, height-spring pass; sim-statusbar 5 of 5 runs on the final build (4 of 5 on the first, the first run
after the server started, as on d885904c). iOS: see the PR.

# Upgrade to Exact d885904c (2026-11-26), from 98ed61fb

930 upstream commits (main at d885904c, "The web's safe-area rounds solve as the kernel's and measure at rest (#1888)").
`exact.mjs` and `.site/exact.mjs` name the new checkout (`~/.exact/exact2/d885904c...`, a plain clone + `bun install`);
`bun exact.mjs update` changed nothing else; `bun exact.mjs lock` moved taffy 0.14.0 -> 0.16.0 (path) and rustc-hash.

## What broke, and the fixes

- **Demos app**: one Contract error. Alert Drawer transitioned `border-radius`, which Exact now refuses (a layout
  property; `-exact-layout-transition` animates the frame). It never animated: the old runtime refused the whole
  string (corner and shadow both snapped); now the corner snaps and the shadow springs, for the first time. Everything else builds with 0 errors.
- **Site (`.site/`)**: the compiler now checks every value an attribute can take, dead branches with constant props
  included ("translate none", an animation named `Bar`), and `translate` no longer takes `clamp()`/`vw`. MorphSquare
  takes its transitions and animations whole; the bottom sheet's pre-measure position is a margin.
- **Exact bug, worked around**: the web build boots the view at build time without a `CSS` global, and unguarded
  `CSS.supports` calls throw there ("boot refused while building the view: ReferenceError: CSS is not defined"):
  `host/web-js/tree.js` `lineHeight` (new in b96453ffa) and the translate/scale checks generated by `rows.rs` and
  `style.rs`. `.site/app.ts` defines a stand-in only where `CSS` is missing. To report upstream.
- **A refused value, silently dropped**: `lineHeight` now unsets a `clamp()` line-height in the browser too: /course's
  "Reanimate.dev" title lost its 40/36 px. Its two steps are now `web/head.css` (`course-title`); it was the site's only
  computed line-height.
- **The local Apple patch** (`.parity/exact-issues/radius-reduced.patch`, the reduced corner radii in
  `Surface.swift`): still not upstream; the line moved (113 → 156). Re-applied to the new checkout, the patch file
  regenerated against d885904c. Every earlier upgrade re-applied it.
- **Site patches to the Demos web artifact** (`.site/tools/demos-web/patches.ts`): two are fixed upstream and gone
  (exit ghosts of adjacent siblings; the height spring that snapped), checked by `tools/parity/composable-text.ts` and
  `height-spring.ts` passing without them. The other five still apply.

## Checked (site composed with the new demos artifact, served locally)

head parity with live 173/173; links 689/689 + 389 legacy; sim-history, sim-read, sim-goto, mouse-scroll pass;
sim-statusbar 4 of 5 runs (the first, right after the server started, saw one ink jump); composable-text and
height-spring pass; the three articles with interactive boxes 0.02-0.08 % pixels against live. Not checked: the iOS
app (no native build or device run in this upgrade).

# Upgrade to Exact 98ed61fb (2026-11-23), from 2180d806

360 upstream commits (1,419 files). The app is on `98ed61fb2a7d618ce90af2c40f349bb9ea91c706` (upstream `main`), a new detached
worktree of the shared object store (`git -C ~/.exact/exact2/94b8671f... worktree add --detach ~/.exact/exact2/98ed61fb... 98ed61fb...`);
its `target`, `node_modules` and the Hermes installer's `target` are APFS clones (`cp -cRp`) of the 2180d806 checkout's.
`exact.mjs`'s `seed` (set by hand in #114, which `update` keeps as it is) now names the new checkout; `bun exact.mjs update` changed
nothing else in the repo; `bun exact.mjs lock` resolved `Cargo.lock` (wgpu 30.0.1 -> 30.0.2, exact-route and sha2 new deps of
Exact's own crates). Toolchain (1.99.1), wasm-bindgen pin (0.2.130) and the Hermes pin are unchanged: no machine setup needed.

## What broke

Nothing the app writes. The Contract compiler builds `app.contract` with 0 errors, the Swift modules (`modules/apple`) and the
GPU crate compile unchanged, and every test passes. The changes that touch what the app uses (portal elements, the iOS bar's
closed set, a dialog's header as its sheet's bar, sheet detents on dialogs, translucent web canvases, Android first content)
needed no edit here.

## Workarounds

- Removed: the web page module's `GPUCanvasContext.configure` override (2b9ad379, `modules/web/index.js`), which configured
  every canvas `premultiplied` because wgpu's WebGPU backend listed only `opaque`. Upstream 452bfeae1 pins wgpu 30.0.2 for the
  web, whose WebGPU backend lists `[Opaque, PreMultiplied]`, and `gpu/src/target.rs::alpha_mode` picks `PreMultiplied` for a
  surface that is not opaque and `Opaque` for one that is (alpha 1 everywhere by `Surface::opaque`'s contract: the same pixels as
  premultiplied). Verified without the override, dev and production builds in headless Chrome with WebGPU: sudoku's overlay
  canvases are configured `premultiplied` and the board shows through (the bug the override fixed was an all-black page);
  translucent surfaces (chessboard, fractal-glass, airbnb-slider, telegram-theme-switch, the sculptures/art-gallery overlays)
  `premultiplied`, opaque ones (card-shader-reflections, fibonacci-shader, the full-screen layers) `opaque`.
- Kept: `inspiration-sheet` (`modules/apple/InspirationSheet.swift`). da39d2e5f gives a Contract `dialog` sheet detents, a
  grabber and a fitted height on iOS, but the sheet opens from the full-screen demo route, which still cannot present a
  `dialog` (demos/route-alert.contract), and the module's look (system material, icon, the capsule action) is not a dialog's.
  Not equivalent, so not replaced.
- Kept: `gpu/Cargo.toml`'s native `wgpu` `std` feature (#114). Exact builds wgpu with `std` since b768e92c0, so on this pin it is
  redundant; it keeps the warm-up's error scope per thread on any older checkout a fresh clone could still link.
- Local patch (`Surface.swift`, `BorderPaint.reduced`): still NOT fixed upstream on 98ed61fb (line 158 passes the authored
  radii; neither file changed upstream). Re-applied in the new checkout, uncommitted there; `radius-reduced.patch` applies as is.

## Checked (iPhone 17 simulator D3D786DE, and headless Chrome with WebGPU)

| check | result |
|---|---|
| `contract build app.contract --errors-only` | 0 errors |
| `tools/lint.sh contract` | 0 new problems (39 accepted in the baseline, 11 baseline entries now fixed) |
| `tools/lint.sh ts` | tsconfig.json clean (.parity: 58, not gating) |
| `tools/lint.sh rust` | rustfmt OK; clippy 5 lints above `rust-lint-baseline.txt` (approx_constant, chunks_exact_to_as_chunks, field_reassign_with_default, unused_mut, unused_variables), all in app files this upgrade does not touch: the baseline was recorded on rustc 1.97.0 (2026-11-15), the repo is on 1.99.1 since c193f394. Not from this upgrade |
| `cargo test -p demos-gpu` | 366 passed, 7 ignored; `tests/warm_configure.rs` 1 passed |
| `cargo check -p demos-gpu --target wasm32-unknown-unknown` | clean |
| iOS simulator build (`ios --run`) | built and launched (cargo 233 s, swift 147 s, cold for the new checkout's host crates) |
| first home frame (`startup-measure.sh -n 3 -a`, load 6.5) | warm runs 0.37 and 0.60 s, cold first run 1.73 s; the app's own first commit (`probe_first_commit_ms`) 16.5 and 24.7 ms warm, vs 15.9 and 16.6 ms on 2180d806 (load ~4.8). No upstream Apple-host commit in the range touches launch, plan apply or image decoding, so the difference is load, not a regression; 0 placeholders, 0 search flash frames. To settle it: alternate old and new builds in A/B pairs, 10+ each at load < 5, drop each cold first run, compare medians. |
| launch stress (tools/launch-stress.md, strict, random 0.5 s SIGSTOP stalls) | 43 sessions, 43 grouped closes, 0 bad, no `error scopes` panic, app alive, no new crash report |
| close gesture, pull-to-search, a search result's close, Inspiration sheet | all as before (the sheet: grabber, fitted, system material, drag to dismiss) |
| 14 demos by deep link vs the 2180d806 build (before) | same pictures: RMSE 1.1-2.1 % (clock, animation phase); fibonacci-shader 3.8 % and fractal-glass 6.4 % are animating shaders |
| web dev server: framed launcher + 11 demos open/close (chessboard by the pull) | all open and close, 0 page exceptions |
| production web build, `load.ts`, cable 1x desktop | 5.75 MB / 145 requests; FCP 0.49-0.66 s, launcher drawn 0.62-0.76 s, GPU ready 4.7-5.2 s; 1 long task 127-130 ms (2026-11-23 final: 0.90 / 0.98 / 5.12 s) |
| same, 4G + 4x CPU, 390 x 844 | FCP 2.10-2.13 s, launcher 3.35-3.48 s, GPU ready 8.97-8.99 s; long tasks 2 / 622-629 ms / max 548-555 (final: 2.77 / 4.02-4.18 / 9.65 s; 3 / 1097-1101 / 971-977) |

Noticed while checking, not from the upgrade: `tools/lint.sh generated` reports a stale `Architecture.generated.swift`
(line counts); a tap on the web launcher within ~0.7 s of an arrow-key page change is taken by the settling pager, as on iOS
(`tools/web-perf/runtime.ts`'s 700 ms wait can miss an icon off page 1).

## Rollback

`git revert` this upgrade's commits, then `EXACT=~/.exact/exact2/2180d806c4d7a3668c6423ea34cda497be26ad4d bun exact.mjs ios --run --sim <udid>`
(and the dev server with the same `EXACT=`). The 2180d806 checkout is untouched (its `Surface.swift` patch and `target` included).

# Upgrade to Exact 2180d806 (2026-11-20), from c193f394

14 upstream commits (98 files: host/apple ExactKit batch/publication timing, web-js, contract lower/syntax/cli, runner; nothing the
app calls changed). The app is on `2180d806c4d7a3668c6423ea34cda497be26ad4d` (upstream `main`), a git worktree of the same object
store (`~/.exact/exact2/<hash>`), made as before: `git worktree add --detach <path> origin/main` from the c193f394 checkout, then
`EXACT=<path> bun exact.mjs update` (the `.exact/checkout` symlink now points there; nothing in the repo changed, no hash is
committed) and `lock` ("current; no changes"). To save disk, the new checkout's `target`, `node_modules` and the Hermes installer
`target` were APFS clones (`cp -cRp`) of the old checkout's: only what the build rewrites takes space.

- Fixed upstream (expo/exact#1133, our report): b768e92c0 builds wgpu with `std` in the native GPU module and the Ink renderer, so
  validation error scopes are per thread again. `gpu/src/warm.rs` has its scope back (see below); `cargo test -p demos-gpu` still 336.
- Local patch (`Surface.swift`, `BorderPaint.reduced`): still NOT fixed upstream on 2180d806 (line 158 passes the authored radii);
  re-applied in the new checkout (uncommitted there), `radius-reduced.patch` applies as is. Do not `git clean`/`checkout` it.
- Machine setup: the Hermes bundles for aarch64-apple-ios-sim and aarch64-apple-ios were already installed for this pin; the
  wasm-bindgen 0.2.130 CLI is still first on `PATH` for the dev server. Build with `CARGO_INCREMENTAL=0` on a tight disk (each
  incremental dir is 1.5-6 GB).
- Checked on the iPhone 17 sim (D3D786DE): contract build 0 errors, Contract linter 0 new problems (50 accepted baseline),
  `cargo test -p demos-gpu` 336 passed, `cargo check` for wasm32 demos-gpu and draw2d/motion/gestures/noise/pressto clean.
  Cold start (`tools/startup-measure.sh -n 5 -a`, machine load 6.6 median): first home frame 0.40 s, fully bright 0.60 s (c193f394 at
  load ~7: 0.37 / 0.57; 730abad1 at load ~4: 0.27 / 0.47); the first run of five is the cold-cache one (1.67 / 1.87 s), the other four
  0.33-0.60 / 0.53-0.80. Launch stress (tools/launch-stress.md, strict, with random 0.5 s SIGSTOP stalls): 35 sessions, 35 grouped
  closes, 0 bad, no `error scopes` panic, no new Demos crash report. An earlier run at machine load 40-60 hit one
  `opens ungrouped` (the route was adopted 2.2 s after the touch, past the 2 s window): a starved machine, not reproduced at load 7.
- `gpu/src/warm.rs`: the warm-up frame has its validation scope back (it was removed in 65646a7a for #1133). Benefit: a shader or
  pipeline validation error in the warm frame is reported and dropped instead of aborting the app. Verified by the stress run above.
- Rollback: `git revert` the two commits of this upgrade (warm.rs scope, notes), then point the build at the old checkout:
  `EXACT=~/.exact/exact2/c193f39435fdc24000ba2edeb48eda6acc64fc36 bun exact.mjs ios --run --sim <udid>` (and the dev server with the
  same `EXACT=`; the gitignored `.exact/checkout` symlink is re-pointed by it). The c193f394 checkout keeps its sources and its `Surface.swift` patch; its `target` was removed (a cache, a cold
  rebuild). The 730abad1 checkout is untouched.

# Upgrade to Exact c193f394 (2026-11-20), from 730abad1 (2026-11-14)

1,370 upstream commits. The app is on `c193f39435fdc24000ba2edeb48eda6acc64fc36`, a git worktree of the same object store
as the older checkouts (`~/.exact/exact2/<hash>`). The old checkout `730abad1...` is untouched (its `Surface.swift` patch
included) and is the rollback.

## What changed for the app

- `exact.mjs`, `AGENTS.md`/`CLAUDE.md`, `Cargo.toml`, `apple/` and `web/` `Cargo.toml`, `app.json` `$schema`, `package.json`
  (`@exact/motion`), `rust-toolchain.toml` (1.97.0 to 1.99.1): `bun exact.mjs update` + `lock`. The checkout is now
  `.exact/checkout`, a gitignored symlink `exact.mjs` creates; no commit hash is in the committed paths any more.
- `gpu/Cargo.toml`: `wasm-bindgen = "=0.2.130"` (what `lock` asked for: the web build's CLI version).
- exact-gpu 0.4: `Surface::device_ready(features, limits)`; `InputEvent::Pointer` has `shift_key ctrl_key alt_key meta_key`
  (`gpu/src/warm.rs` and 115 test constructors).
- exact-gpu wraps each canvas render in a wgpu error scope, and wgpu has no `std` feature there, so its error scopes are one
  stack for all threads. The warm-up thread's own scope (`gpu/src/warm.rs`) then interleaved with the main thread's and
  panicked ("error scopes must be popped in reverse order") during the first ~60 s after launch, under rapid open/close
  (launch-stress). The warm frame now runs without a scope. Any other app thread that pushes a scope has the same hazard.
- Nothing changed in `app.contract`, the Swift modules (`modules/apple`) or the Contract linter (0 new findings).

## Machine setup the new checkout needed (once)

`rustup target add aarch64-apple-ios-sim aarch64-apple-ios --toolchain 1.99.1`; the Hermes bundle
(`cargo run --manifest-path <checkout>/vendor/ibex/crates/hermes-lean-sys-installer/Cargo.toml -- --target aarch64-apple-ios-sim`);
`bun install --frozen-lockfile` in the checkout (the contract build imports rolldown); `cargo fetch --locked` in the checkout
(the web build resolves offline); wasm-bindgen CLI 0.2.130 (the dev server needs the CLI to match the pin). The one in
`~/.cargo/bin` is 0.2.127 (other checkouts use it), so 0.2.130 is in `~/.exact/bindgen-0.2.130/bin`, first on `PATH` for the
dev server: `PATH=~/.exact/bindgen-0.2.130/bin:$PATH bun exact.mjs web --port 5341 --lan`.

## Adopted / kept

- Adopted: nothing new to adopt was needed for it to work; the new "native modules linked by use" seams link our 18 modules from
  `app.json` `modules` as is.
- Kept: `background_color` / `color_scheme_dark` `#141414`. The docs say the default launch ground is the app's own background
  only where nothing paints over it to the screen's edges; the home's full-bleed wallpaper does, so the default would be
  `systemBackground` (white in a light scheme). Not changed, not measured.
- Kept: the page-dots hatch (`PageDots.swift` reads the pager's scroll view in `pageScrollerHatch`); it works unchanged, and
  #1043's "a route hatch reads its content scroll view when it asks" was not needed to prove anything more.

## Local patch

`host/apple/Sources/ExactKit/Surface.swift` (`BorderPaint.reduced(...)`, `.parity/exact-issues/radius-reduced.md`):
NOT fixed upstream (line 158 still passes the authored radii). Re-applied in the new checkout, uncommitted there as in the old
one; `radius-reduced.patch` applies as is (a line number differs). A new checkout of c193f394 without it loses the transition
corner fix. It is also in the working tree of `~/.exact/exact2/c193f394...`: do not `git clean`/`checkout` that checkout.

## Rollback

`git revert 65646a7a 9493e4e2` (or `git checkout f885e208 -- exact/demos`: the app lived in exact/demos then), then `EXACT=~/.exact/exact2/730abad161c2a5f6cd1f34ea164cda8d9ad6b358 bun exact.mjs ios --run --sim <udid>`
and restart the dev server with `EXACT=` the same (the old toolchain 1.97.0 and `~/.cargo/bin/wasm-bindgen` 0.2.127 are still installed).
