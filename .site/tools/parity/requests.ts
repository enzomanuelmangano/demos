#!/usr/bin/env bun
// What a visit asks the host for, counted where the host counts it: every request that leaves the browser, 304s
// included (the launcher's pictures were two thirds of them, docs/decisions.md D27; a GPU demo's were up to 98 more,
// D28; the site's own pages asked for up to 26 at every visit, D29).
//   bun tools/parity/requests.ts [http://127.0.0.1:4310] [--pw <dir>] [--list]   (exit 1 on a failure)
// The origin is a local tools/serve.ts of a composed tree, never the live site: a run is a few hundred requests. They
// go through a counting proxy started here. Chrome always; --pw <dir> adds Playwright's WebKit (tools/parity/safari.ts
// says how to set it up), the engine that asked for every icon again at each demo opened on a return visit.
// Checks, per engine:
// 1. /demos at 1440, cold: the launcher's pack once, none of its pictures, the whole page within its budget; and every
//    picture drawn in the framed phone. The GPU module's files, which follow the pack where there is a GPU (files.js,
//    decisions.md D32), are counted apart: each at most once.
// 2. The app full screen (a phone), cold: the same. Then a demo opened and closed: no picture.
// 3. The app again in the same tab: no picture, a small budget. Then a demo opened and closed: no picture.
// 4. The app's script and the pack slow: the pack is asked for once the script is in, never before (it would hold the
//    app back). Until its bytes are in, a picture makes no request, draws nothing (an <img> without a source draws an
//    outline) and answers as a loading one, with no `load`; then every picture is drawn.
// 5. The pack gone (404): every picture is still drawn, each from its own file, with the bytes the pack gave it. The pack
//    cut short halfway: it goes on where it was, and no picture is asked for; by a host that cuts it each time and knows
//    no ranges, those it did not give come from their own files. The page loaded again or closed before the pack is in:
//    no picture is asked for on its way out (a browser stops the pack while the page is still there).
// 6. The GPU demos' pictures, asked for as a demo's canvas asks (so without a GPU too): one file a demo and none of its
//    pieces, each piece with its own file's bytes. The file cut short, or its demo closed on the way and opened again (in
//    the framed app): it goes on where it was. The file gone, or cut short each time: what it did not give comes from
//    the pieces' own files. The page loaded again before the file is in: nothing of it asked for on its way out. Then Art
//    Gallery opened for real: in Chrome on a software GPU, so in CI too.
// 7. The site's own pages, a page of each kind scrolled to its end: every picture drawn, no more asked for than its
//    budget, and the covers' file only by /articles; then again in the same tab: none. The covers' file whole, gone, or
//    cut short halfway: every card draws its own cover, what the file did not give from the covers' own files; and once
//    the page's runtime starts (the menu pressed) no cover is asked for again, as Safari's engine did. /articles left
//    before the file is in (loaded again: Chrome keeps for the back button a page left for another): it asks for no
//    cover on its way out.
// --list prints the requests of each step.
import { join } from 'node:path';
import { launch, newPage } from './cdp.ts';

const args = process.argv.slice(2);
const opt = (n: string) => { const i = args.indexOf(n); return i < 0 ? undefined : args[i + 1]; };
const origin = (args[0]?.startsWith('http') ? args[0] : 'http://127.0.0.1:4310').replace(/\/$/, '');
if (!/^http:\/\/(127\.0\.0\.1|localhost)(:|$)/.test(origin)) throw new Error(`requests: ${origin} is not a local server (tools/serve.ts)`);
const BUDGET = { demos: 20, app: 14, again: 4, page: 12 }; // page: a page of the site, all of it
const PICTURE = /^\/demos\/app\/assets\/(?:app-icons\/|web\/home-wallpaper)/, PACK = /^\/demos\/app\/assets\/launcher-/;
const SCRIPT = /^\/demos\/app\/app-[^/]+\.js$/, SENT = "(the app's script is sent)";
// The site's pages, one of each kind, in one tab: how many of the site's pictures each may ask for the first time (the
// tab's icon is the first page's). A return asks for none, and for nothing but the page. The series before /articles: after it, the covers' file would
// come from the cache, and a series that asks for it would not be counted.
const PAGES: Record<string, number> = {
  '/': 1, '/series/thoughts': 3, '/articles': 0, '/articles/the-hidden-gems-of-react-native': 6, '/articles/checkbox-interactions': 0, '/apps': 1,
  '/course': 1, '/inspirations': 0, '/demos/toast': 1,
};
const OF_THE_SITE = /^\/(?!demos\/app\/).*\.(?:webp|avif|png|jpe?g|gif|svg|ico)$/, COVERS = /^\/assets\/covers-/, COVER = /-card\.webp$/;
const GPU_MODULE = /^\/demos\/app\/(?:gpu-[\w-]+\.js|gpu_bg-[\w-]+\.wasm|assets\/demos-gpu-images\/chunks\/shaders-[\w-]+\.wgsl)$/;
const GPU_PACK = /^\/demos\/app\/assets\/gpu-/, GPU_PIECE = /^\/demos\/app\/assets\/demos-gpu-images\/chunks\/.*\.\d+$/;
let failed = 0;
const check = (ok: boolean, what: string) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) failed++; };

let seen: string[] = [], packHeld: Promise<void> | null = null, scriptLate = 0;
/** What becomes of the launcher's pack: gone (404); cut short halfway, once or always (by a host that knows no ranges
    either); or stuck after a tenth. */
let packFault: 'gone' | 'once' | 'always' | 'stuck' | null = null, packRanges: (string | null)[] = [];
/** What becomes of a GPU demo's file: gone (404); cut short halfway, once or always (by a host that knows no ranges
    either); stuck there until the page hangs up; or silent after its first bytes. */
let gpuFault: 'gone' | 'once' | 'always' | 'stuck' | 'silent' | null = null, hungUp = false, ranges: (string | null)[] = [];
/** What becomes of the covers' file: gone, cut short halfway, or stuck after a tenth. */
let coversFault: 'gone' | 'cut short halfway' | 'stuck' | null = null;
const proxy = Bun.serve({
  port: 0, hostname: '127.0.0.1', idleTimeout: 0,
  async fetch(req) {
    const { pathname, search } = new URL(req.url);
    seen.push(pathname);
    if (PACK.test(pathname)) { packRanges.push(req.headers.get('range')); await packHeld; }
    if (PACK.test(pathname) && packFault) {
      const headers = { 'access-control-allow-origin': '*' }, fault = packFault;
      if (fault === 'gone') return new Response('gone', { status: 404, headers });
      if (fault === 'once') packFault = null;
      const whole = new Uint8Array(await (await fetch(origin + pathname)).arrayBuffer()), part = whole.slice(0, whole.length / (fault === 'stuck' ? 10 : 2));
      return new Response(fault === 'stuck' ? new ReadableStream({ start(c) { c.enqueue(part); } }) : part, { headers });
    }
    if (COVERS.test(pathname) && coversFault === 'gone') return new Response('gone', { status: 404 });
    if (COVERS.test(pathname) && coversFault) {
      const whole = new Uint8Array(await (await fetch(origin + pathname)).arrayBuffer()), stuck = coversFault === 'stuck', part = whole.slice(0, whole.length / (stuck ? 10 : 2));
      return new Response(stuck ? new ReadableStream({ start(c) { c.enqueue(part); } }) : part);
    }
    if (GPU_PACK.test(pathname)) ranges.push(req.headers.get('range'));
    if (GPU_PACK.test(pathname) && gpuFault) {
      const cors = { 'access-control-allow-origin': '*' }, fault = gpuFault;
      if (fault === 'gone') return new Response('gone', { status: 404, headers: cors });
      if (fault === 'once') gpuFault = null;
      const whole = new Uint8Array(await (await fetch(origin + pathname)).arrayBuffer()), half = whole.slice(0, whole.length >> 1);
      if (fault === 'once' || fault === 'always') return new Response(half, { headers: cors });
      return new Response(new ReadableStream({ start(c) { c.enqueue(fault === 'stuck' ? half : whole.slice(0, 1000)); }, cancel() { hungUp = true; } }), { headers: cors });
    }
    const headers = new Headers(req.headers);
    headers.set('accept-encoding', 'identity'); // the local server compresses at the first ask, for seconds
    const r = await fetch(origin + pathname + search, { headers, redirect: 'manual', decompress: false } as RequestInit);
    if (scriptLate && SCRIPT.test(pathname)) { await Bun.sleep(scriptLate); seen.push(SENT); }
    return new Response(r.status === 304 ? null : r.body, { status: r.status, headers: r.headers });
  },
});
const base = `http://127.0.0.1:${proxy.port}`;

// `app`: in the framed app's own document (a sandboxed frame, another process in Chrome).
type Tab = { goto(path: string): Promise<unknown>; eval<T>(expression: string): Promise<T>; app<T>(expression: string): Promise<T>; close(): Promise<unknown> };
type Engine = { name: string; tab(width: number): Promise<Tab>; quit(): unknown };
const chrome = async (software = false): Promise<Engine> => {
  const { cdp, kill } = await launch({ port: software ? 9391 : 9390, software });
  const app = async (expression: string) => {
    const frame = (await cdp.send('Target.getTargets')).targetInfos.filter((t: any) => t.type === 'iframe' && t.url.includes('/demos/app/')).pop();
    const { sessionId } = await cdp.send('Target.attachToTarget', { targetId: frame.targetId, flatten: true });
    return (await cdp.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }, sessionId)).result.value;
  };
  return { name: 'chrome', quit: kill, tab: async (width) => { const p = await newPage(cdp, width); return { goto: (path) => p.goto(base + path), eval: (e) => p.eval(e), app, close: () => p.close() }; } };
};
const webkit = async (dir: string): Promise<Engine> => {
  const pw: any = await import(join(dir, 'node_modules/playwright/index.mjs')).catch(() => import(join(dir, 'node_modules/playwright-core/index.mjs')));
  const browser = await pw.webkit.launch();
  return { name: 'webkit', quit: () => browser.close(), tab: async (width) => {
    const ctx = await browser.newContext({ viewport: { width, height: width < 800 ? 844 : 900 }, hasTouch: width < 800, isMobile: width < 800 }), page = await ctx.newPage();
    const app = async (e: string) => page.frames().find((f: any) => f.url().includes('/demos/app/')).evaluate(e);
    return { goto: (path) => page.goto(base + path, { waitUntil: 'commit' }), eval: (e) => page.evaluate(e), app, close: () => ctx.close() };
  } };
};

const until = async (tab: Tab, expression: string, ms = 30000, where: 'eval' | 'app' = 'eval') => { for (const t = Date.now(); Date.now() - t < ms; await Bun.sleep(100)) if (await tab[where]<boolean>(expression).catch(() => false)) return true; return false; };
const DRAWN = `document.images.length > 100 && [...document.images].every((i) => i.complete && i.naturalWidth > 0)`;
// Every picture's bytes, in the page's order.
const PRINTS = `Promise.all([...document.images].map(async (i) => new Uint8Array(await (await fetch(i.currentSrc)).arrayBuffer()).reduce((h, b) => (Math.imul(h, 31) + b) | 0, 0))).then(String)`;
// A tap on the app's topmost element of that testId, as its own handlers hear it.
const tap = (tab: Tab, id: string) => tab.eval<boolean>(`(() => { const e = [...document.querySelectorAll('[data-testid="${id}"]')].filter((e) => e.getBoundingClientRect().width).pop(); if (!e) return false;
  const r = e.getBoundingClientRect(), at = { bubbles: true, cancelable: true, composed: true, clientX: r.x + r.width / 2, clientY: r.y + r.height / 2, pointerId: 7, pointerType: 'touch', isPrimary: true, button: 0 };
  e.dispatchEvent(new PointerEvent('pointerdown', { ...at, buttons: 1 })); e.dispatchEvent(new PointerEvent('pointerup', at)); e.dispatchEvent(new MouseEvent('click', at)); return true; })()`);

// The GPU demos' files as the page is given them (tools/demos-web/gpu-pack.ts), and every piece's own bytes, summed.
const PACKS: [string, [string, number][]][] = JSON.parse(/const PACKS = (\[\[.*?\]); \/\/ /.exec(await (await fetch(`${origin}/demos/app/`)).text())?.[1] ?? '[]');
const pieces = Object.fromEntries(PACKS.map(([file, pictures]) => [file, pictures.flatMap(([picture, size]) => Array.from({ length: Math.ceil(size / 65536) }, (_, i) => `assets/demos-gpu-images/chunks/${picture}.${i}`))]));
const sum = (b: Uint8Array) => b.reduce((h, x) => (Math.imul(h, 31) + x) | 0, b.length);
const own: Record<string, string> = {};
for (const [file, names] of Object.entries(pieces)) {
  const sums: number[] = [];
  for (const n of names) sums.push(sum(new Uint8Array(await (await fetch(`${origin}/demos/app/${n}`)).arrayBuffer())));
  own[file] = sums.join();
}
// As the host asks for a canvas's files (its gpu-assets.js): eight at a time, each try with a signal of its own.
const asked = (names: string[]) => `(async (names) => { const sums = [], next = names.entries(); window.closing = new AbortController(); await Promise.all(Array.from({ length: 8 }, async () => { for (const [i, name] of next) {
  const answer = await fetch(new URL(name, document.baseURI), { signal: closing.signal }); sums[i] = (${sum})(new Uint8Array(await answer.arrayBuffer())); } })); return sums.join(); })(${JSON.stringify(names)})`;

async function run(engine: Engine) {
  const step = async (what: string, work: () => Promise<boolean>, budget: number | null, packs: number[]) => {
    seen = [];
    const ok = await work();
    await Bun.sleep(1500); // what the page still asks for once it is up
    const pictures = seen.filter((p) => PICTURE.test(p)).length, pack = seen.filter((p) => PACK.test(p)).length;
    const gpu = seen.filter((p) => GPU_MODULE.test(p)), others = seen.length - gpu.length;
    check(ok && pictures === 0 && packs.includes(pack) && new Set(gpu).size === gpu.length && (budget === null || others <= budget),
      `${engine.name} ${what}: ${others} requests${budget === null ? '' : ` (at most ${budget})`}, ${pictures} pictures, ${pack} pack, ${gpu.length} of the GPU module's${ok ? '' : ': the page did not get there'}`);
    if (args.includes('--list')) console.log(seen.map((p) => `       ${p}`).join('\n'));
  };
  const demo = (tab: Tab) => async () => await tap(tab, 'icon-composable-text') && await until(tab, `!!document.querySelector('[data-testid="demo-composable-text"]') && !!document.querySelector('[data-testid="close"]')`)
    && (await Bun.sleep(1200), await tap(tab, 'close')) && await until(tab, `!document.querySelector('[data-testid="demo-composable-text"]')`);

  const page = await engine.tab(1440);
  await step('/demos, cold', async () => { await page.goto('/demos'); return await until(page, `!!document.querySelector('iframe[data-ready]')`, 55000) && until(page, DRAWN, 30000, 'app'); }, BUDGET.demos, [1]);
  await page.close();

  const phone = await engine.tab(390);
  await step('the app on a phone, cold', async () => { await phone.goto('/demos/app/'); return until(phone, DRAWN); }, BUDGET.app, [1]);
  await step('  a demo opened and closed', demo(phone), null, [0]);
  await phone.goto('/robots.txt'); // another document, then the app again
  // Playwright's WebKit is a private session, with nothing on disk: it may ask for the pack once more, and for every
  // file when the system is short of memory (its cache in memory goes).
  const [budget, packs] = engine.name === 'webkit' ? [BUDGET.app, [0, 1]] : [BUDGET.again, [0]];
  await step('the app on a phone, again', async () => { await phone.goto('/demos/app/'); return until(phone, DRAWN); }, budget, packs);
  await step('  a demo opened and closed', demo(phone), null, [0]);
  const prints = await phone.eval<string>(PRINTS); // last: it asks for every picture itself
  await phone.close();

  let release = () => {};
  packHeld = new Promise((r) => { release = r; });
  scriptLate = 700;
  const slow = await engine.tab(390);
  seen = [];
  await slow.goto('/demos/app/');
  const mounted = await until(slow, `document.images.length > 100`);
  scriptLate = 0;
  check(seen.includes(SENT) && seen.findIndex((p) => PACK.test(p)) > seen.indexOf(SENT), `${engine.name} the app's script slow: the pack is asked for after it`);
  // Listened to and asked for again: a `load` of what they hold meanwhile would be heard now.
  await slow.eval(`(() => { window.loads = 0; for (const i of document.images) { i.addEventListener('load', () => window.loads++); i.src = i.src; } })()`);
  await Bun.sleep(1000);
  const waits = await slow.eval<boolean>(`window.loads === 0 && [...document.images].every((i) => !i.complete && i.hasAttribute('src') && i.src.startsWith(location.href + 'assets/'))`);
  check(mounted && waits && !seen.some((p) => PICTURE.test(p)), `${engine.name} the pack slow: its pictures wait without a request, an outline or a \`load\``);
  release();
  packHeld = null;
  const filled = await until(slow, DRAWN);
  await Bun.sleep(500);
  check(filled && !seen.some((p) => PICTURE.test(p)) && await slow.eval<boolean>(`window.loads === document.images.length`), `${engine.name} the pack slow: then every picture is drawn from it, with one \`load\` each`);
  await slow.close();

  for (const [fault, what] of [['gone', 'gone'], ['once', 'cut short halfway'], ['always', 'cut short halfway each time']] as const) {
    packFault = fault;
    const late = await engine.tab(390);
    [seen, packRanges] = [[], []];
    await late.goto('/demos/app/');
    const drawn = await until(late, DRAWN), files = seen.filter((p) => PICTURE.test(p)).length, tries = packRanges.map((r) => r ?? 'whole').join(', ');
    const well = fault === 'gone' ? files > 100 && packRanges.length === 1 : fault === 'once' ? files === 0 && /^whole, bytes=[1-9]\d+-$/.test(tries) : files > 0 && files < 100 && packRanges.length === 2;
    check(drawn && well, `${engine.name} the pack ${what}: every picture drawn, ${files} from their own files; the pack asked for: ${tries}`);
    check(!!prints && prints === await late.eval<string>(PRINTS), `${engine.name} the pack ${what}: the same pictures, in the same places, as from the whole pack`);
    packFault = null;
    await late.close();
  }
  for (const [path, width] of [['/demos', 1440], ['/demos/app/', 390]] as const) {
    packFault = 'stuck';
    const early = await engine.tab(width), asks = () => seen.filter((p) => PICTURE.test(p)).length;
    // The pack is in the first tenth: the pictures wait, the launcher has mounted them all.
    const begun = () => until(early, `[...document.images].filter((i) => i.currentSrc.startsWith('blob:')).length > 5 && document.images.length > 100`, 55000, path === '/demos' ? 'app' : 'eval');
    await early.goto(path);
    const first = await begun();
    seen = [];
    await early.eval('location.reload()').catch(() => {});
    await Bun.sleep(1500);
    const reload = asks(), second = await begun();
    seen = [];
    await early.close();
    await Bun.sleep(1500);
    packFault = null;
    check(first && second && reload + asks() === 0, `${engine.name} ${path} with its pack on the way: loaded again, ${reload} pictures asked for on its way out; closed, ${asks()}${first && second ? '' : ': the page did not get there'}`);
  }

  const demo1 = await engine.tab(390), all = Object.keys(pieces), one = all.find((f) => f.includes('swipe-cards')) ?? all[0];
  const counted = () => ({ files: seen.filter((p) => GPU_PACK.test(p)).length, pieces: seen.filter((p) => GPU_PIECE.test(p)).length });
  await demo1.goto('/demos/app/');
  await until(demo1, DRAWN);
  seen = [];
  let right = 0;
  for (const file of all) if (await demo1.eval<string>(asked(pieces[file])) === own[file]) right++;
  const first = counted();
  check(all.length >= 10 && right === all.length && first.files === all.length && first.pieces === 0,
    `${engine.name} the pictures of ${all.length} GPU demos (${Object.values(pieces).flat().length} pieces): ${right} right, ${first.files} files, ${first.pieces} pieces asked for`);
  await demo1.close();
  const half = PACKS.find(([f]) => f === one)![1].reduce((n, [, size]) => n + size, 8) >> 1; // 8: a file's mark
  for (const [fault, what] of [['gone', 'gone'], ['once', 'cut short halfway'], ['always', 'cut short halfway each time']] as const) {
    const tab = await engine.tab(390);
    await tab.goto('/demos/app/');
    await until(tab, DRAWN);
    gpuFault = fault;
    [seen, ranges] = [[], []];
    const same = await tab.eval<string>(asked(pieces[one])) === own[one], { files, pieces: n } = counted(), of = pieces[one].length, on = `,bytes=${half}-`;
    check(same && (fault === 'gone' ? files === 1 && n === of : fault === 'once' ? ranges.join() === on && n === 0 : ranges.join() === on && n > 0 && n < of),
      `${engine.name} a GPU demo's file ${what}: its pictures are right, ${files} asked for, ${n} of its ${of} pieces from their own files`);
    gpuFault = null;
    await tab.close();
  }
  for (const [fault, what] of [['silent', 'just begun'], ['stuck', 'half in']] as const) {
    const tab = await engine.tab(390);
    await tab.goto('/demos/app/');
    await until(tab, DRAWN);
    gpuFault = fault;
    seen = [];
    await tab.eval(`void ${asked(pieces[one])}.catch(() => {})`);
    await Bun.sleep(700);
    const { files } = counted();
    seen = [];
    await tab.eval('location.reload()').catch(() => {});
    await Bun.sleep(1500);
    const out = counted();
    gpuFault = null;
    check(files === 1 && out.files + out.pieces === 0, `${engine.name} the page loaded again with a GPU demo's file ${what}: ${out.files} files and ${out.pieces} pieces asked for on its way out`);
    await tab.close();
  }
  const shut = await engine.tab(1440);
  await shut.goto('/demos');
  await until(shut, `!!document.querySelector('iframe[data-ready]')`, 55000);
  await until(shut, DRAWN, 30000, 'app');
  gpuFault = 'stuck';
  hungUp = false;
  [seen, ranges] = [[], []];
  await shut.app(`void ${asked(pieces[one])}.catch(() => {})`);
  await Bun.sleep(1500);
  await shut.app('closing.abort()');
  for (let i = 0; i < 50 && !hungUp; i++) await Bun.sleep(100);
  gpuFault = null;
  const stopped = counted();
  const again = await shut.app<string>(asked(pieces[one])) === own[one], after = counted();
  check(hungUp && stopped.files === 1 && stopped.pieces === 0 && again && ranges.join() === `,bytes=${half}-` && after.pieces === 0,
    `${engine.name} a GPU demo closed on the way: its file stops; opened again, it goes on where it was (${ranges.at(-1)})`);
  await shut.close();

  // Opened for real, by the app and its GPU module: Chrome's on a software GPU, WebKit's where it has one.
  const browser = engine.name === 'chrome' ? await chrome(true) : engine, real = await browser.tab(390), gallery = all.find((f) => f.includes('art-gallery'))!;
  seen = [];
  await real.goto('/demos/app/demo/art-gallery');
  for (let i = 0; i < (browser === engine ? 300 : 900) && !seen.some((p) => GPU_PACK.test(p) || GPU_PIECE.test(p)); i++) await Bun.sleep(100); // a software GPU on a busy machine
  // The host hides a canvas until its surface has presented a frame, which this one does once every picture is in (one it
  // has not sized yet, 300 wide, is not hidden), and again when the GPU is lost: shown, and still a second later.
  const shown = `[...document.querySelectorAll('canvas')].some((c) => c.width >= innerWidth && c.style.visibility !== 'hidden')`;
  const drew = seen.some((p) => p.endsWith(gallery)) && await until(real, shown, 60000) && (await Bun.sleep(1000), await real.eval<boolean>(shown)), its = counted();
  if (its.files || its.pieces || browser !== engine) check(drew && its.files === 1 && its.pieces === 0, `${engine.name} Art Gallery opened: ${drew ? 'drawn' : 'NOT drawn'}, ${its.files} file, ${its.pieces} of its ${pieces[gallery].length} pieces`);
  else console.log(`--   ${engine.name} Art Gallery opened: not checked, this browser has no GPU`);
  await real.close();
  if (browser !== engine) await browser.quit();

  // Every picture of the page itself (GitHub's are another host's) drawn, past the one transparent pixel a cover waits in.
  const SEEN = `[...document.images].filter((i) => i.getClientRects().length && (/^(blob|data):/.test(i.src) || i.src.startsWith(location.origin)))`;
  const toItsEnd = async (tab: Tab, path: string) => {
    seen = [];
    await tab.goto(path);
    await until(tab, `document.readyState === 'complete'`);
    await tab.eval(`(async () => { for (let y = 0; y < document.scrollingElement.scrollHeight; y += 600) { scrollTo(0, y); await new Promise((r) => setTimeout(r, 40)); } })()`);
    const drawn = await until(tab, `${SEEN}.every((i) => i.complete && i.naturalWidth > 1)`);
    await Bun.sleep(700); // what the page still asks for
    return { drawn, all: seen.length, pictures: seen.filter((p) => OF_THE_SITE.test(p)), covers: seen.filter((p) => COVERS.test(p)).length, own: seen.filter((p) => COVER.test(p)).length, on: await tab.eval<number>(`${SEEN}.length`) };
  };
  const site = await engine.tab(1440), leave = async () => { await site.goto('/robots.txt'); await Bun.sleep(300); };
  seen = [];
  await leave();
  // For a page without an icon Chrome asks for one of its own, once: here, not on the first page's count.
  for (const t = Date.now(); engine.name === 'chrome' && !seen.includes('/favicon.ico') && Date.now() - t < 5000;) await Bun.sleep(50);
  for (const [path, budget] of Object.entries(PAGES)) {
    const a = await toItsEnd(site, path), grid = path === '/articles' ? 1 : 0;
    // /apps draws a still where the browser has no WebGPU (web/gpu-guard.js), as CI's Chrome has none.
    const most = budget + (path === '/apps' && await site.eval<boolean>(`document.documentElement.hasAttribute('data-gpu')`) ? 1 : 0);
    await leave();
    const b = await toItsEnd(site, path), [again, file] = engine.name === 'webkit' ? [most, grid] : [0, 0]; // a private session (above)
    await leave();
    const whole = path.startsWith('/demos') ? BUDGET.demos : BUDGET.page, [left, back] = engine.name === 'webkit' ? [Infinity, Infinity] : [whole, path.startsWith('/demos') ? whole : 2];
    check(a.drawn && b.drawn && a.pictures.length <= most && a.covers === grid && b.pictures.length <= again && b.covers <= file && a.all <= left && b.all <= back,
      `${engine.name} ${path}: ${a.on} pictures drawn, ${a.pictures.length} asked for (at most ${most}), ${a.covers} file of covers, ${a.all} requests in all; again ${b.pictures.length} (at most ${again}), ${b.covers}, ${b.all}`);
    if (args.includes('--list')) console.log([...a.pictures, '-- again', ...b.pictures].map((p) => `       ${p}`).join('\n'));
  }
  await site.close();
  // The bytes each card's cover is drawn from, summed, are its own file's.
  const theirOwn = async (tab: Tab) => {
    const cards = await tab.eval<[string, number][]>(`Promise.all([...document.images].filter((i) => /-card\\.webp\\?v=/.test(i.getAttribute('src'))).map(async (i) => [i.getAttribute('src'), (${sum})(new Uint8Array(await (await fetch(i.currentSrc)).arrayBuffer()))]))`);
    return (await Promise.all(cards.map(async ([address, s]) => s === sum(new Uint8Array(await (await fetch(origin + address)).arrayBuffer()))))).filter(Boolean).length;
  };
  for (const fault of [null, 'gone', 'cut short halfway'] as const) {
    const tab = await engine.tab(390);
    coversFault = fault;
    const { drawn, covers, own, on } = await toItsEnd(tab, '/articles');
    coversFault = null;
    seen = [];
    await tab.eval(`document.querySelector('[aria-controls="mobile-menu"]').click()`);
    const started = await until(tab, `document.querySelector('[aria-controls="mobile-menu"]').getAttribute('aria-expanded') === 'true'`);
    await Bun.sleep(1000);
    const later = seen.filter((p) => COVER.test(p) || COVERS.test(p)).length, its = await theirOwn(tab);
    check(drawn && on > 20 && its === on && covers === 1 && (fault ? fault === 'gone' ? own === on : own > 0 && own < on : own === 0) && started && later === 0,
      `${engine.name} the covers' file ${fault ?? 'whole'}: ${on} covers drawn, ${its} the right ones, ${own} from their own files; ${started ? `${later} asked for once the runtime starts` : 'the runtime did NOT start'}`);
    await tab.close();
  }
  // The browser stops the file while the page it leaves is still there.
  const early = await engine.tab(1440);
  coversFault = 'stuck';
  await early.goto('/articles');
  const begun = await until(early, `[...document.images].some((i) => i.currentSrc.startsWith('blob:'))`);
  seen = [];
  await early.eval('location.reload()').catch(() => {});
  for (let i = 0; i < 100 && !seen.some((p) => COVERS.test(p)); i++) await Bun.sleep(50);
  await Bun.sleep(700);
  coversFault = null;
  const out = seen.filter((p) => COVER.test(p)).length;
  check(begun && seen.some((p) => COVERS.test(p)) && out === 0, `${engine.name} /articles loaded again before its covers are in: ${out} asked for on its way out`);
  await early.close();
}

for (const start of [() => chrome(), ...(opt('--pw') ? [() => webkit(opt('--pw')!)] : [])]) {
  const engine = await start();
  try { await run(engine); } catch (e) { check(false, `${engine.name}: the run stopped: ${String(e).slice(0, 200)}`); } finally { await engine.quit(); }
}
proxy.stop(true);
console.log(failed ? `${failed} failed` : 'all passed');
process.exit(failed ? 1 : 0);
