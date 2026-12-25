#!/usr/bin/env bun
// The whole deploy build, run by Vercel's own Git integration (.site/vercel.json; docs/deploy.md). It does what
// .github/workflows/site-deploy.yml does, on Vercel's build machine, and leaves the Build Output API tree in
// .site/.vercel/output, which Vercel serves as is.
//
//   0. The toolchain, every build (the site's own web build compiles Exact's tools with Rust too: Exact ships no
//      prebuilt set): rustup and `exact setup --platform web`, downloaded anew into /tmp. What has to be compiled is
//      kept between builds instead: Exact's tools (~/.cache/exact, linked there) and wasm-bindgen's programs. The
//      directory kept is .vercel/cache of the REPO's root, not of this one: until 2026-12-25 it was .site/.vercel/cache,
//      nothing was ever kept, and every build compiled the Demos app again. HOME itself stays (rustup refuses another
//      one; bun reads its config there).
//   1. The Demos app's web artifact (/demos/app/), keyed by its inputs (tools/demos-web/build.ts --key-only): taken
//      from the cache when the key is there, else built (the wasm build) and kept.
//   2. The site: Exact at the site's seed, the content modules, the accounts' public settings from the project's
//      environment variables (written to the gitignored .env.local the build reads), `bun run build`.
//   3. Compose (tools/compose.ts): the site at /, the artifact at /demos/app/, routes, /api/* to LEGACY_API_ORIGIN.
//
// Environment (Vercel project settings, all public values; none is a secret): SITE_ACCOUNTS=1 with
// EXPO_PUBLIC_ACCESS_KEY, EXPO_PUBLIC_AMPLITUDE_API_KEY, EXPO_PUBLIC_SENTRY_DSN, optionally EXPO_PUBLIC_WEBSITE_URL,
// and LEGACY_API_ORIGIN (the old Next deployment that keeps /api/*). SKIP_HEAD_PARITY=1 skips the head comparison
// with the live site. VERCEL_ENV=production refuses a build without the accounts and the old API (the workflow's rule).
import { chmodSync, cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { spawnSync } from 'node:child_process';

const SITE = resolve(import.meta.dir, '..');
const ROOT = resolve(SITE, '..');
const CACHE = join(ROOT, '.vercel/cache/reactiive-site');
const TOOLCHAIN = '/tmp/reactiive-toolchain';
const BINDGEN = ['wasm-bindgen', 'wasm-bindgen-test-runner', 'wasm2es6js'];
const env = process.env;
// On Vercel, the toolchain's homes in /tmp and the compiled tools in the kept cache (step 0); elsewhere (a developer's machine) its own.
if (env.VERCEL) {
  env.RUSTUP_HOME = join(TOOLCHAIN, 'rustup');
  env.CARGO_HOME = join(TOOLCHAIN, 'cargo');
  env.PLAYWRIGHT_BROWSERS_PATH = join(TOOLCHAIN, 'ms-playwright');
  env.PATH = `${join(env.CARGO_HOME, 'bin')}:${env.PATH}`;
  // Exact's compiled tools live in ~/.cache/exact (scripts/tools.mjs cacheDir): a link into the cache.
  const link = join(env.HOME ?? '/root', '.cache/exact'), kept = join(CACHE, 'exact-tools');
  mkdirSync(kept, { recursive: true });
  mkdirSync(join(env.HOME ?? '/root', '.cache'), { recursive: true });
  if (!existsSync(link)) symlinkSync(kept, link);
} else env.PATH = `${join(env.HOME ?? '', '.cargo/bin')}:${env.PATH}`;
if (env.VERCEL) console.log(`kept from an earlier build: ${existsSync(CACHE) ? readdirSync(CACHE).join(', ') : 'nothing'}`);
const t0 = Date.now();
const step = (what: string) => console.log(`\n▸ ${what} (+${Math.round((Date.now() - t0) / 1000)} s)`);
const run = (cmd: string, opts: { cwd?: string; env?: Record<string, string | undefined> } = {}) => {
  console.log(`$ ${cmd}`);
  const r = spawnSync('bash', ['-c', cmd], { cwd: opts.cwd ?? SITE, stdio: 'inherit', env: { ...env, ...opts.env } });
  if (r.status !== 0) throw new Error(`failed (${r.status}): ${cmd}`);
};
const out = (cmd: string, cwd = SITE) => {
  const r = spawnSync('bash', ['-c', cmd], { cwd, encoding: 'utf8', env });
  if (r.status !== 0) throw new Error(`failed: ${cmd}\n${r.stderr}`);
  return r.stdout.trim();
};
// The Exact commit an app pins: exact.mjs's `const seed = ".../<40 hex>";`.
const seedOf = (file: string) => {
  const m = /^const seed = ".*\/([0-9a-f]{40})";$/m.exec(readFileSync(file, 'utf8'));
  if (!m) throw new Error(`no Exact seed in ${file}`);
  return m[1];
};
// expo/exact at a commit, once per build machine.
const exactAt = (sha: string) => {
  const dir = `/tmp/exact-${sha.slice(0, 12)}`;
  if (!existsSync(join(dir, 'scripts/exact.mjs'))) {
    rmSync(dir, { recursive: true, force: true });
    run(`git init -q ${dir} && cd ${dir} && git remote add origin https://github.com/expo/exact.git && git fetch -q --depth 1 origin ${sha} && git checkout -q FETCH_HEAD`);
  }
  // Its own dependencies (the web build's type check imports rolldown from them).
  if (!existsSync(join(dir, 'node_modules'))) run('bun install --frozen-lockfile', { cwd: dir });
  return dir;
};

// ---- the accounts and the old API go together (the workflow's rule) --------------------------------------------
const accounts = env.SITE_ACCOUNTS === '1', legacy = !!env.LEGACY_API_ORIGIN;
if (!(accounts && legacy)) {
  const msg = `SITE_ACCOUNTS is '${env.SITE_ACCOUNTS ?? 'unset'}' and LEGACY_API_ORIGIN is ${legacy ? 'set' : 'unset'}: production needs SITE_ACCOUNTS=1 and LEGACY_API_ORIGIN (with EXPO_PUBLIC_ACCESS_KEY), or readers lose their session at the cutover (docs/deploy.md)`;
  if (env.VERCEL_ENV === 'production') throw new Error(msg);
  console.warn(`warning: ${msg}`);
}

// ---- 0. the toolchain --------------------------------------------------------------------------------------------
if (spawnSync('bash', ['-c', 'command -v cargo'], { env }).status !== 0) {
  step('rustup (first build: cached for the next ones)');
  run(`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --no-modify-path`);
}
const exact = exactAt(seedOf(join(ROOT, 'exact.mjs')));
// The root Cargo.toml names the vendored crates under .exact/checkout; setup reads it, so the link comes first.
mkdirSync(join(ROOT, '.exact'), { recursive: true });
run(`ln -sfn ${exact} ${join(ROOT, '.exact/checkout')}`);
// wasm-bindgen compiled by an earlier build: setup takes it if its version is the one it wants.
const keptBin = join(CACHE, 'bin'), cargoBin = join(env.CARGO_HOME ?? '', 'bin');
if (env.VERCEL && existsSync(keptBin)) for (const n of readdirSync(keptBin)) { cpSync(join(keptBin, n), join(cargoBin, n)); chmodSync(join(cargoBin, n), 0o755); }
step('exact setup --platform web');
run(`bun ${exact}/scripts/exact.mjs setup --platform web`, { cwd: ROOT });

// ---- 1. the Demos app's web artifact -----------------------------------------------------------------------------
step('the demos artifact');
const key = out('bun tools/demos-web/build.ts --key-only').split('\n').pop()!;
const artifact = join(SITE, '.out/demos-web', key);
const cached = join(CACHE, 'demos-web', key);
if (existsSync(join(cached, 'dist'))) {
  console.log(`cache hit: ${key}`);
  mkdirSync(join(SITE, '.out/demos-web'), { recursive: true });
  cpSync(cached, artifact, { recursive: true });
} else {
  console.log(`cache miss: ${key}: building the Demos app's web (Rust to wasm; the first build takes a while)`);
  // Vercel's image (Amazon Linux 2023) lacks the system libraries Chrome needs, and the demos' web build starts
  // Chrome on Linux to read the native modules' factory roster (tools/demos-web/build.ts). dnf, as the build's root;
  // only here, where Chrome runs. A failure is shown (pipefail), not fatal: the roster's own error then says more.
  if (env.VERCEL && spawnSync('bash', ['-c', 'command -v dnf'], { env }).status === 0) {
    step('Chrome\'s system libraries (dnf)');
    run('set -o pipefail; dnf install -y -q nss nspr atk at-spi2-atk at-spi2-core cups-libs libdrm libxkbcommon libXcomposite libXdamage libXrandr libXfixes libXext libX11 libxcb mesa-libgbm pango cairo alsa-lib expat dbus-libs libxshmfence 2>&1 | tail -5 || echo "warning: dnf could not install every Chrome library"');
  }
  step('the demos web build');
  // Its Rust target dir stays out of the kept cache: it is GBs, and Vercel keeps a build cache only while it is under
  // its limit (5 GB), so with it nothing was kept and every build compiled Exact's tools and this app again. Once
  // the artifact is cached (below) no build needs the target dir.
  run('bun .site/tools/demos-web/build.ts', { cwd: ROOT, env: { EXACT: exact, CARGO_TARGET_DIR: '/tmp/demos-web-target', DEMOS_WEB_SCRATCH: '/tmp/demos-web-src' } });
  if (!existsSync(join(artifact, 'dist'))) throw new Error(`the demos build left no ${artifact}/dist`);
  // One artifact in the cache: the newest.
  rmSync(join(CACHE, 'demos-web'), { recursive: true, force: true });
  mkdirSync(join(CACHE, 'demos-web'), { recursive: true });
  cpSync(artifact, cached, { recursive: true });
}

// ---- 2. the site -------------------------------------------------------------------------------------------------
step('the site');
const siteExact = exactAt(seedOf(join(SITE, 'exact.mjs')));
run('bun tools/gen-content.ts');
if (accounts) {
  if (!env.EXPO_PUBLIC_ACCESS_KEY) throw new Error('SITE_ACCOUNTS=1 needs EXPO_PUBLIC_ACCESS_KEY (docs/storage.md)');
  const lines = ['SITE_ACCOUNTS=1', `EXPO_PUBLIC_WEBSITE_URL=${env.EXPO_PUBLIC_WEBSITE_URL || 'https://reactiive.io'}`];
  if (env.EXPO_PUBLIC_AMPLITUDE_API_KEY) lines.push(`EXPO_PUBLIC_AMPLITUDE_API_KEY=${env.EXPO_PUBLIC_AMPLITUDE_API_KEY}`);
  if (env.EXPO_PUBLIC_SENTRY_DSN) lines.push(`EXPO_PUBLIC_SENTRY_DSN=${env.EXPO_PUBLIC_SENTRY_DSN}`);
  lines.push(`EXPO_PUBLIC_ACCESS_KEY=${env.EXPO_PUBLIC_ACCESS_KEY}`);
  writeFileSync(join(SITE, '.env.local'), lines.join('\n') + '\n', { mode: 0o600 });
  run('bun tools/storage-bridge.ts --check-key');
}
run('bun run build', { env: { EXACT: siteExact, SITE_ORIGIN: env.SITE_ORIGIN || 'https://reactiive.io' } });
// Parity with the old Next site, whose heads are kept in the repo (.content/head-live.json): it asks no site for anything.
if (env.SKIP_HEAD_PARITY !== '1') { step('head parity with the old site'); run('bun tools/parity/head-diff.ts --ours dist'); }

// ---- 3. compose ----------------------------------------------------------------------------------------------------
step('compose');
run('bun tools/compose.ts', { env: { SITE_ORIGIN: env.SITE_ORIGIN || 'https://reactiive.io' } });
// What the next build finds: wasm-bindgen's programs beside the artifact and Exact's tools. Those pile up over Exact's
// versions, and the kept cache is limited to 5 GB: past 2 GB they start again.
if (env.VERCEL) {
  mkdirSync(keptBin, { recursive: true });
  for (const n of BINDGEN) if (existsSync(join(cargoBin, n))) cpSync(join(cargoBin, n), join(keptBin, n));
  const mb = Number(out(`du -sm ${join(CACHE, 'exact-tools')} | cut -f1`));
  if (mb > 2048) rmSync(join(CACHE, 'exact-tools'), { recursive: true, force: true });
  console.log(`kept for the next build:\n${out(`du -sh ${CACHE}/*`)}`);
}
console.log(`\nvercel-build: .vercel/output ready (${readdirSync(join(SITE, '.vercel/output/static')).length} entries at the root) in ${Math.round((Date.now() - t0) / 1000)} s`);
