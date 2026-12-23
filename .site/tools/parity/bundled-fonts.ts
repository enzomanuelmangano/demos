#!/usr/bin/env bun
// A demo's text in one of the app's own fonts is drawn in it, and a visit asks for no font but those it draws with. When
// either fails the text is there, in the system's font, and nothing says so:
// - The web module finds a view's face by its file's name, which the build decides (`rolling-count … family=
//   "FiraCode-Regular"`, ../modules/web/index.js; docs/decisions.md D30).
// - The launcher's pack brings the fonts (tools/demos-web/launcher-pack.js, D31): opened from the launcher a demo asks for
//   none, and at its own address for its own alone. With no pack to be had, from the font's own file.
//   bun tools/parity/bundled-fonts.ts <origin> [--port p]
// Every demo the pack lists is opened both ways, and one for each font without the pack. Each text whose family is one of the app's needs the browser to draw
// it with a font of the page's (CSS.getPlatformFontsForNode: a face can be loaded and not drawn), that family's face
// loaded, and each such view the face of the file its contract names. A demo that draws its text on the iPhone only, or
// once it is used, is named and passed over; the fonts it asks for are counted all the same.
import { launch, newPage } from './cdp.ts';

const args = process.argv.slice(2), origin = args[0];
if (!origin?.startsWith('http')) { console.error('usage: bun tools/parity/bundled-fonts.ts <origin> [--port p]'); process.exit(2); }
const found = /const PACK = (\{.*?\}), index = /.exec(await (await fetch(`${origin}/demos/app/`)).text());
if (!found) throw new Error('bundled-fonts: no pack with fonts in /demos/app/: tools/demos-web/launcher-pack.ts writes it otherwise now');
const pack: { pictures: unknown[]; fonts: [string, number, object, string][]; demos: string[][] } = JSON.parse(found[1]);
const fileOf = new Map(pack.fonts.map(([family, , , path]) => [family, path.split('/').pop()!]));

// Each text, shadow trees included: its family, that family's face, and what the view asked for.
const READ = `(() => { const out = [], els = window.__texts = [], bare = (s) => s.replace(/["']/g, ''), faces = [...document.fonts], rules = [...document.styleSheets].flatMap((s) => { try { return [...s.cssRules]; } catch { return []; } }).filter((r) => r instanceof CSSFontFaceRule);
  const walk = (root, asked) => { for (const e of root.querySelectorAll('*')) {
    if (e.shadowRoot) walk(e.shadowRoot, e.localName === 'rolling-count' ? JSON.parse(e.getAttribute('data-nativeviewprops') || '{}').family : null);
    if (![...e.childNodes].some((n) => n.nodeType === 3 && n.data.trim()) || !e.getClientRects().length) continue;
    const family = bare(getComputedStyle(e).fontFamily.split(',')[0]), rule = rules.find((r) => bare(r.style.getPropertyValue('font-family')) === family);
    if (!asked && !family.startsWith('ExactPlanStack')) continue;
    els.push(e);
    out.push({ text: e.textContent.slice(0, 20), family, asked: asked || null, file: rule ? /fonts\\/([^"')]+)/.exec(rule.style.getPropertyValue('src'))[1] : null, loaded: faces.some((f) => bare(f.family) === family && f.status === 'loaded') });
  } };
  walk(document, null); return out; })()`;
const TAP = (id: string) => `(() => { const e = [...document.querySelectorAll('[data-testid=${JSON.stringify(id)}]')].filter((e) => e.getBoundingClientRect().width).pop(); if (!e) return false; const r = e.getBoundingClientRect(), at = { bubbles: true, cancelable: true, composed: true, clientX: r.x + r.width / 2, clientY: r.y + r.height / 2, pointerId: 1, pointerType: 'touch', isPrimary: true, button: 0 };
  e.dispatchEvent(new PointerEvent('pointerdown', { ...at, buttons: 1 })); e.dispatchEvent(new PointerEvent('pointerup', at)); e.dispatchEvent(new MouseEvent('click', at)); return true; })()`;
const READY = `[...document.images].filter((i) => i.currentSrc.startsWith('blob:') && i.complete).length >= ${pack.pictures.length - 10} && [...document.fonts].filter((f) => f.status === 'loaded').length >= ${pack.fonts.length}`;
const FILES = `document.images.length > 100 && [...document.images].every((i) => i.complete && i.naturalWidth) && document.querySelector('style[data-exact-faces]').media === 'all'`;

const at = args.indexOf('--port'), { cdp, kill } = await launch({ port: at < 0 ? 9340 : Number(args[at + 1]) });
let failed = 0, texts = 0, views = 0;
type Way = 'from the launcher' | 'at its own address' | 'from the launcher, no pack';
async function open(slug: string, own: string[], way: Way) {
  const page = await newPage(cdp, 390), asked: string[] = [], launcher = way !== 'at its own address', gone = way === 'from the launcher, no pack';
  page.on((e) => { if (e.method === 'Network.requestWillBeSent' && /^http.*\.(woff2?|ttf|otf)$/.test(e.params.request.url)) asked.push(e.params.request.url.split('/').pop()!); });
  const until = async (x: string, ms: number) => { for (const t = Date.now(); Date.now() - t < ms; await Bun.sleep(150)) if (await page.eval<boolean>(x).catch(() => false)) return true; return false; };
  let up = true;
  if (gone) {
    page.on((e) => { if (e.method === 'Fetch.requestPaused') void page.send('Fetch.fulfillRequest', { requestId: e.params.requestId, responseCode: 404 }).catch(() => {}); });
    await page.send('Fetch.enable', { patterns: [{ urlPattern: '*/assets/launcher-*' }] });
  }
  if (launcher) {
    await page.goto(`${origin}/demos/app/`);
    up = await until(gone ? FILES : READY, 30000) && (await Bun.sleep(500), await page.eval<boolean>(TAP(`icon-${slug}`)));
  } else await page.goto(`${origin}/demos/app/demo/${slug}`);
  up &&= await until(`!!document.querySelector('[data-testid=${JSON.stringify(slug)}], [data-testid=${JSON.stringify(`demo-${slug}`)}]')`, 30000);
  type Text = { text: string; family: string; asked: string | null; file: string | null; loaded: boolean; drawn?: string };
  const right = (t: Text) => t.loaded && !t.drawn && (!t.asked || !!t.file?.startsWith(t.asked));
  // What the browser draws each text with, when that is not a font of the page's alone. A demo that moves replaces its
  // texts meanwhile: one that is gone by then is left out.
  const drawn = async (texts: Text[]) => {
    await page.send('DOM.getDocument', { depth: 0 });
    const list = await page.send('Runtime.evaluate', { expression: 'window.__texts' }), there: Text[] = [];
    const { result } = await page.send('Runtime.getProperties', { objectId: list.result.objectId, ownProperties: true });
    for (const { name, value } of result) if (/^\d+$/.test(name) && texts[name]) {
      const { objectId } = value, { nodeId } = await page.send('DOM.requestNode', { objectId }), { fonts } = await page.send('CSS.getPlatformFontsForNode', { nodeId });
      if (!fonts.length && !(await page.send('Runtime.callFunctionOn', { objectId, returnByValue: true, functionDeclaration: 'function () { return this.isConnected && !!this.getClientRects().length; }' })).result.value) continue;
      there.push({ ...texts[name], ...((!fonts.length || fonts.some((f: any) => !f.isCustomFont)) && { drawn: fonts.map((f: any) => f.familyName).join(', ') || 'nothing' }) });
    }
    return there;
  };
  await page.send('DOM.enable'); await page.send('CSS.enable');
  // The demo is up, then a while for a text to come and its face to load.
  let all: Text[] = [];
  for (const t = Date.now(); up && Date.now() - t < 5000; await Bun.sleep(200)) {
    all = await page.eval<Text[]>(READ).then(drawn).catch(() => []);
    if (all.length && all.every(right) && Date.now() - t > 1500) break;
  }
  const wrong = all.filter((t) => !right(t)), files = [...new Set(asked)].sort(), due = (launcher && !gone ? [] : own).map((family) => fileOf.get(family)!).sort();
  // Without the pack a font is asked for as a text needs it: the demo may name one that nothing on its first screen does.
  const fair = gone ? files.every((f) => due.includes(f)) && !!files.length === !!all.length : files.join() === due.join();
  const ok = up && !wrong.length && fair && asked.length === files.length;
  texts += all.length; views += all.filter((t) => t.asked).length;
  if (!ok) failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${slug}, ${way}: ${!up ? 'did not open' : `${all.length ? `${all.length} texts${wrong.length ? `, ${wrong.length} drawn otherwise: ${JSON.stringify(wrong[0])}` : ''}` : 'no such text yet'}; fonts asked for: ${asked.join(', ') || 'none'}${fair ? '' : `, ${due.join(', ') || 'none'} expected`}`}`);
  await page.close();
}
const each = new Set(pack.fonts.map(([family]) => pack.demos.find(([, ...own]) => own.includes(family))!));
const jobs = [...pack.demos.flatMap(([slug, ...own]) => (['at its own address', 'from the launcher'] as Way[]).map((way) => () => open(slug, own, way))), ...[...each].map(([slug, ...own]) => () => open(slug, own, 'from the launcher, no pack'))];
await Promise.all([1, 2, 3].map(async () => { for (let job; (job = jobs.shift());) await job(); }));
kill();
if (!texts || !views) { console.log(`FAIL ${texts} texts and ${views} of the module's views in a bundled font: one of them is not checked any more`); failed++; }
console.log(failed ? 'bundled-fonts: FAILED' : `bundled-fonts: ${texts} texts of ${pack.demos.length} demos, each in its own font`);
process.exit(failed ? 1 : 0);
