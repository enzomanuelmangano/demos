#!/usr/bin/env bun
// The first frame of each GPU demo, as its canvas draws it, for tools/demos-web/waiting.js to show while the GPU module
// is on its way (docs/decisions.md D32): tools/demos-web/first-frames/<slug>.webp, the framed phone's canvas (420 x 912), and
// <slug>.phone.webp, the whole page of a phone (393 x 690, a browser's bars less).
// Re-run for a demo whose first frame changed, or a new one (needs cwebp):
//   bun tools/first-frames.ts <origin of the composed site> [slug …, default every demo of demos.contract]
// A demo without a big canvas, or whose canvas starts empty or not twice alike (drawn at random, or from the date), gets none.
import { spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { launch, newPage } from './parity/cdp.ts';

const [origin = 'http://127.0.0.1:4310', ...only] = process.argv.slice(2);
const out = process.env.FIRST_FRAMES_OUT ?? join(import.meta.dir, 'demos-web/first-frames'), MOST = 60_000, SMALLEST = 90_000;
const demos = [...readFileSync(join(import.meta.dir, '../../demos.contract'), 'utf8').matchAll(/\bDemo\(slug="([^"]+)"/g)].map((m) => m[1]);
const queue = only.length ? only : [...new Set(demos)];
mkdirSync(out, { recursive: true });

// In the page: a copy of the big canvas's first frame, taken as the GPU is given it (a WebGPU canvas is empty after).
const HOOK = `(() => {
  if (!navigator.gpu) return;
  const drawn = new Set(), { getCurrentTexture } = GPUCanvasContext.prototype, { submit } = GPUQueue.prototype;
  GPUCanvasContext.prototype.getCurrentTexture = function () { drawn.add(this.canvas); return getCurrentTexture.call(this); };
  GPUQueue.prototype.submit = function (...a) {
    submit.apply(this, a);
    for (const canvas of drawn) {
      const box = canvas.getBoundingClientRect?.();
      if (window.__first || !box || box.width * box.height < 393 * 690 / 5) continue;
      const copy = document.createElement('canvas');
      copy.width = canvas.width; copy.height = canvas.height;
      copy.getContext('2d').drawImage(canvas, 0, 0);
      window.__first = copy;
    }
    drawn.clear();
  };
})()`;
const { cdp, kill } = await launch({ port: 9372 });
type Frame = { png: string; small: number[] };
/** The frame of one fresh open: null without a big canvas in 3 s, 'empty' when every pixel is as the first. */
async function open(slug: string, phone: boolean): Promise<Frame | 'empty' | null> {
  const page = await newPage(cdp, phone ? 393 : 1200, { height: phone ? 690 : 1032, scale: 2 });
  try {
    await page.send('Page.addScriptToEvaluateOnNewDocument', { source: HOOK });
    await page.goto(`${origin}/demos/app/demo/${slug}`);
    for (let i = 0; i < 35; i++) {
      await Bun.sleep(200);
      if (i === 15 && !(await page.eval(`[...document.querySelectorAll('canvas[data-surface]')].some((c) => c.clientWidth * c.clientHeight > 393 * 690 / 5)`))) return null;
      const frame = await page.eval<Frame | 'empty' | null>(`(() => {
        const c = window.__first; if (!c) return null;
        const small = document.createElement('canvas'); small.width = 105; small.height = 228;
        const g = small.getContext('2d'); g.drawImage(c, 0, 0, 105, 228);
        const p = [...g.getImageData(0, 0, 105, 228).data];
        let differ = 0;
        for (let i = 0; i < p.length; i += 4) if ([0, 1, 2, 3].reduce((sum, k) => sum + Math.abs(p[i + k] - p[k]), 0) > 24) differ++;
        return differ < 60 ? 'empty' : { png: c.toDataURL('image/png'), small: p };
      })()`);
      if (frame) return frame;
    }
    throw new Error('its canvas drew nothing in 7 s');
  } finally { await page.close(); }
}
/** Whether it has a canvas. */
async function take(slug: string, phone: boolean) {
  const name = `${slug}${phone ? '.phone' : ''}`, webp = join(out, `${name}.webp`);
  rmSync(webp, { force: true });
  const one = await open(slug, phone).catch(() => open(slug, phone)); // again: its one draw may come before its layout
  if (!one || one === 'empty') { console.log(`${name}: none, ${one ?? 'no big canvas'}`); return one !== null; }
  const two = await open(slug, phone).catch(() => open(slug, phone));
  let differ = 0;
  if (two && two !== 'empty') for (let i = 0; i < one.small.length; i += 4) if ([0, 1, 2, 3].reduce((sum, k) => sum + Math.abs(one.small[i + k] - two.small[i + k]), 0) > 60) differ++;
  if (!two || two === 'empty' || differ > 60) { console.log(`${name}: none, not twice alike (${differ})`); return true; }
  const file = join(tmpdir(), `first-frame-${process.pid}-${name}.png`);
  writeFileSync(file, Buffer.from(one.png.split(',')[1], 'base64'));
  let size = 0;
  for (const [q, width] of [['70', '630'], ['50', '630'], ['30', '630'], ['30', '420'], ['10', '420']]) { // the last ones: a wall of photos
    const r = spawnSync('cwebp', ['-quiet', '-q', q, '-alpha_q', '80', '-m', '6', '-resize', width, '0', file, '-o', webp], { stdio: 'inherit' });
    if (r.status) throw new Error('cwebp failed');
    size = Bun.file(webp).size;
    if (size <= MOST) break;
  }
  rmSync(file);
  if (size > SMALLEST) rmSync(webp);
  console.log(`${name}: ${(size / 1000).toFixed(1)} kB${size > SMALLEST ? ', too much: none' : ''}`);
  return true;
}
let failed = 0;
await Promise.all(Array.from({ length: 5 }, async () => {
  for (let slug; (slug = queue.shift());) {
    try { if (await take(slug, false)) await take(slug, true); } catch (e) { failed = 1; console.log(`${slug}: FAILED ${(e as Error).message}`); }
  }
}));
kill();
process.exit(failed);
