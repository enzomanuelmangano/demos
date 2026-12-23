#!/usr/bin/env bun
// A demo's text drawn by the app's web module in one of the app's own fonts (`rolling-count … family="FiraCode-Regular"`,
// ../modules/web/index.js) is drawn in it: the module finds the face by its file's name, which the build decides
// (docs/decisions.md D30). When it does not, the text is there in the system's font, and nothing says so.
//   bun tools/parity/bundled-fonts.ts <origin> [--port p]
// Every demo whose contract names such a family is opened; each of its views must use a face the page declares, from that
// font's file, loaded. A demo that draws such a view on the iPhone only is named and passed over.
import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { launch, newPage } from './cdp.ts';

const args = process.argv.slice(2), origin = args[0];
if (!origin?.startsWith('http')) { console.error('usage: bun tools/parity/bundled-fonts.ts <origin> [--port p]'); process.exit(2); }
const demos = resolve(import.meta.dir, '../../../demos'), named = new Set<string>();
for (const slug of readdirSync(demos)) {
  const file = join(demos, slug, `${slug}.contract`);
  if (!existsSync(file)) continue;
  if (/^(?![ \t]*\/\/).*\srolling-count\s.*\sfamily="/m.test(readFileSync(file, 'utf8'))) named.add(slug);
}
if (!named.size) throw new Error('bundled-fonts: no demo names a bundled font any more: this check has nothing to check');

// Each view's text: its props' family, the first family it is drawn with, and that face's file and state.
const READ = `[...document.querySelectorAll('rolling-count')].map((e) => {
  const asked = JSON.parse(e.getAttribute('data-nativeviewprops') || '{}').family, text = e.shadowRoot && e.shadowRoot.querySelector('.t');
  if (!asked || !text) return null;
  const family = getComputedStyle(text).fontFamily.split(',')[0].replace(/["']/g, '');
  const rule = [...document.styleSheets].flatMap((s) => { try { return [...s.cssRules]; } catch { return []; } }).find((r) => r instanceof CSSFontFaceRule && r.style.getPropertyValue('font-family').replace(/["']/g, '') === family);
  const face = [...document.fonts].find((f) => f.family.replace(/["']/g, '') === family);
  return { asked, family, file: rule ? /fonts\\/([^"')]+)/.exec(rule.style.getPropertyValue('src'))?.[1] : null, status: face ? face.status : null, text: text.textContent };
}).filter(Boolean)`;
const at = args.indexOf('--port'), { cdp, kill } = await launch({ port: at < 0 ? 9340 : Number(args[at + 1]) });
let failed = 0, checked = 0;
for (const slug of named) {
  const page = await newPage(cdp, 390);
  await page.goto(`${origin}/demos/app/demo/${slug}`);
  const right = (v: any) => v.family.startsWith('ExactPlanStack') && v.file?.startsWith(v.asked) && v.status === 'loaded';
  let views: any[] = [];
  // The demo is up, then a while for a view to come and its face to load.
  const up = `!!document.querySelector('[data-testid=${JSON.stringify(slug)}]')`; let since = 0;
  for (const t = Date.now(); Date.now() - t < 30000 && !(since && Date.now() - since > 5000); await Bun.sleep(200)) {
    if (!since && await page.eval<boolean>(up).catch(() => false)) since = Date.now();
    views = await page.eval<any[]>(READ).catch(() => []);
    if (views.length && views.every(right)) break;
  }
  const wrong = views.filter((v) => !right(v));
  if (views.length) checked++;
  if (wrong.length || !since) failed++;
  console.log(!since ? `FAIL ${slug}: did not open` : !views.length ? `     ${slug}: no such view on the web` : wrong.length ? `FAIL ${slug}: ${wrong.length} of ${views.length} views drawn otherwise: ${JSON.stringify(wrong[0])}` : `ok   ${slug}: ${views.length} views (${[...new Set(views.map((v) => v.file))].join(', ')})`);
  await page.close();
}
kill();
if (!checked) { console.log('FAIL no demo draws a view in a bundled font on the web any more: nothing was checked'); failed++; }
console.log(failed ? 'bundled-fonts: FAILED' : `bundled-fonts: every view of ${checked} demo${checked > 1 ? 's' : ''} in its own font`);
process.exit(failed ? 1 : 0);
