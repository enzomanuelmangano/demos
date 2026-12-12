#!/usr/bin/env bun
// What the /demos still depends on, as one hash: the launcher's first page (the first 28 demos of demos.contract,
// in order, with their icons' bytes) and its wallpaper. The still (assets/images/demos/sim-still.webp) is a picture
// of that page, drawn until the live frame loads; when the page changes and the picture does not, a reload shows the
// old home and then swaps to the new one (it happened when Origami was added, 2026-12-12).
//
//   bun .site/tools/sim-still-key.ts --check   exit 1 when the still was taken of another first page
//   bun .site/tools/sim-still-key.ts --write   record the current first page (tools/sim-still.ts does it)
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const root = join(import.meta.dir, '../..');
const keyFile = join(import.meta.dir, '../assets/images/demos/sim-still.key');
const FIRST_PAGE = 28;

export function stillKey(): string {
  const icons = [...readFileSync(join(root, 'demos.contract'), 'utf8').matchAll(/\bDemo\(slug="[^"]+", name="[^"]*", label=("[^"]*"), icon="([^"]+)"/g)].slice(0, FIRST_PAGE);
  if (icons.length < FIRST_PAGE) throw new Error(`sim-still-key: ${icons.length} demos read from demos.contract, expected at least ${FIRST_PAGE}`);
  const hash = createHash('sha256');
  for (const [, label, icon] of icons) hash.update(label).update(icon).update(readFileSync(join(root, icon)));
  hash.update(readFileSync(join(root, 'assets/home-wallpaper.png')));
  return hash.digest('hex');
}

export function writeStillKey(): void {
  writeFileSync(keyFile, `${stillKey()}\n`);
}

if (import.meta.main) {
  if (process.argv.includes('--write')) {
    writeStillKey();
  } else {
    const recorded = existsSync(keyFile) ? readFileSync(keyFile, 'utf8').trim() : '';
    if (recorded !== stillKey()) {
      console.error('The /demos still (.site/assets/images/demos/sim-still.webp) is a picture of another launcher: its first page');
      console.error('(an icon, a name, the order or the wallpaper) changed since it was taken. Take it again:');
      console.error('  bun exact.mjs web --port 5341                                  (this app, served)');
      console.error('  bun .site/tools/sim-still.ts http://127.0.0.1:5341 /           (needs cwebp)');
      process.exit(1);
    }
    console.log('the /demos still matches the launcher');
  }
}
