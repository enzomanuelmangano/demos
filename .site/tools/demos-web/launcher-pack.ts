// The launcher's pictures (its wallpaper and every demo's icon) as one file, and the script that serves them from it
// (docs/decisions.md D27). Applied by tools/compose.ts to its copy of the artifact, after tools/demos-web/optimize.ts;
// the Demos app's sources and its iOS build keep their files, and so does the deploy: the script falls back to them,
// and an app-*.js a browser kept from an earlier build still asks for them.
// - The pack is the pictures' bytes end to end, in the order the launcher needs them: the first page's icons, the
//   wallpaper (a third of the pack), the other icons as the app lists its demos, so a slow line fills the first page first.
// - Its name carries its content's hash: compose.ts serves it `immutable`, and a page can never read another build's.
// - A picture is asked for under two names: the host puts its content's hash in an <img>'s (`<name>-<hash>.webp`,
//   routes.json `mediaAssets`), and the app's web module names its search list's icons as the app does. The index holds
//   the app's name and the hash.
// - Loud: a wallpaper or icon the app names no longer, or an icon file it names that is missing or of another format,
//   fails the compose instead of quietly going back to a request per picture. After a merge that touches the Demos app
//   alone, .github/workflows/site-demos-web.yml tries it on the new artifact:
//   bun tools/demos-web/launcher-pack.ts --dry-run <dist>
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const WALLPAPER = 'assets/web/home-wallpaper.webp';
/** The app's icon for a slug it does not know (app.contract demoOf): named, never shipped. */
const PLACEHOLDER = 'assets/app-icons/_placeholder.png';
/** The first page: 28 icons, and the two demos listed among them that the web launcher leaves out. */
const FIRST_PAGE = 30;

export function packLauncher(dir: string, dry = false): { file: string; script: string } {
  const { files, mediaAssets }: Record<'files' | 'mediaAssets', Record<string, string>> = JSON.parse(readFileSync(join(dir, 'routes.json'), 'utf8'));
  const script = files['app.js'], app = readFileSync(join(dir, script), 'utf8');
  if (!app.includes(WALLPAPER)) throw new Error(`launcher pack: the app no longer names ${WALLPAPER}`);
  const icons = [...new Set([...app.matchAll(/assets\/app-icons\/[a-z0-9_-]+\.(?:webp|png)/g)].map((m) => m[0]))].filter((p) => p !== PLACEHOLDER);
  if (icons.length < 100) throw new Error(`launcher pack: the app names ${icons.length} icons: they are referenced otherwise now`);
  const paths = [...icons.slice(0, FIRST_PAGE), WALLPAPER, ...icons.slice(FIRST_PAGE)];
  for (const p of paths) {
    if (!existsSync(join(dir, p))) throw new Error(`launcher pack: the app names ${p}, which the build lacks`);
    // launcher-pack.js puts the hash where the host does (host/web-js/elements.js `assetUrl`).
    if (files[p] !== p.replace(/\.\w+$/, `-${mediaAssets?.[p]}$&`)) throw new Error(`launcher pack: the host names ${p} ${files[p]}, with the hash ${mediaAssets?.[p]}: it names its files otherwise now`);
  }
  const pictures = paths.map((p) => readFileSync(join(dir, p))), pack = Buffer.concat(pictures);
  // launcher-pack.js tells the pack from another page in its place by these first bytes, whatever the file's name says.
  for (const [i, p] of paths.entries()) if (!['RIFF', '\x89PNG'].includes(pictures[i].toString('latin1', 0, 4))) throw new Error(`launcher pack: ${p} is neither WebP nor PNG`);
  const file = `assets/launcher-${createHash('sha256').update(pack).digest('hex').slice(0, 16)}.bin`;
  if (!dry) writeFileSync(join(dir, file), pack);
  const source = readFileSync(resolve(import.meta.dir, 'launcher-pack.js'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').trim();
  if (!source.includes("'__LAUNCHER_PACK__'")) throw new Error('launcher pack: launcher-pack.js lost its placeholder');
  const inline = source.replace("'__LAUNCHER_PACK__'", () => JSON.stringify({ file, app: `/${script}`, index: paths.map((p, i) => [p, pictures[i].length, mediaAssets[p]]) }));
  if (inline.includes('</script')) throw new Error('launcher pack: the script cannot be inlined');
  console.log(`launcher pack${dry ? ' (dry run)' : ''}: ${file}: ${paths.length} pictures, ${Math.round(pack.length / 1024)} KB, one request`);
  return { file, script: inline };
}

if (import.meta.main) {
  const i = process.argv.indexOf('--dry-run'), dist = process.argv[i + 1];
  if (i < 0 || !dist) { console.error('usage: bun tools/demos-web/launcher-pack.ts --dry-run <demos dist>'); process.exit(2); }
  try { packLauncher(resolve(dist), true); } catch (e) { console.error(`::error::${(e as Error).message}`); process.exitCode = 1; }
}
