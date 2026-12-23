// The launcher's pictures (its wallpaper and every demo's icon) and the fonts its demos draw text with, as one file, and
// the script that serves them from it (docs/decisions.md D27, D31). Applied by tools/compose.ts to its copy of the
// artifact, after tools/demos-web/optimize.ts; the Demos app's sources and its iOS build keep their files, and so does
// the deploy: the script falls back to them, and an app-*.js a browser kept from an earlier build still asks for them.
// - The pack is the pictures' bytes end to end, in the order the launcher needs them: the first page's icons, the
//   wallpaper (a third of the pack), the other icons as the app lists its demos, so a slow line fills the first page first.
// - Its name carries its content's hash: compose.ts serves it `immutable`, and a page can never read another build's.
// - A picture is asked for under two names: the host puts its content's hash in an <img>'s (`<name>-<hash>.webp`,
//   routes.json `mediaAssets`), and the app's web module names its search list's icons as the app does. The index holds
//   the app's name and the hash.
// - The fonts come after them. The host asks for every font the app bundles, before anything else and at every address: 8
//   requests, for the few demos that draw text with one. It asks by the pages' preloads and again by their @font-face rules
//   (host/web-js/boot-fonts.js), so the preloads go and the rules are off, still there to be read (modules/web/index.js
//   finds a family by its file). From the launcher a demo finds its fonts in the pack; at its own address the script asks
//   for that demo's alone.
// - Loud: a wallpaper or icon the app names no longer, an icon file it names that is missing or of another format, or a
//   font that is declared, asked for or used otherwise fails the compose instead of quietly going back to a request per
//   file. After a merge that touches the Demos app alone, .github/workflows/site-demos-web.yml tries it on the new
//   artifact, as built: its fonts are not WOFF2 yet (optimize.ts). bun tools/demos-web/launcher-pack.ts --dry-run <dist>
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const WALLPAPER = 'assets/web/home-wallpaper.webp';
/** The app's icon for a slug it does not know (app.contract demoOf): named, never shipped. */
const PLACEHOLDER = 'assets/app-icons/_placeholder.png';
/** The first page: 28 icons, and the two demos listed among them that the web launcher leaves out. */
const FIRST_PAGE = 30;
const PAGES = ['index.html', 'shell.html'], RULES = '<style data-exact-faces>';

/** The fonts demos draw text with: each as the page declares it, and each demo's families. */
function fonts(dir: string, files: Record<string, string>, rev: string) {
  const page = readFileSync(join(dir, PAGES[0]), 'utf8');
  const links = page.match(/<link rel="preload" href="[^"]+" as="font" type="font\/(?:woff2|ttf|otf)" crossorigin>\n/g) ?? [];
  const rules = new Map([...page.matchAll(/@font-face\{font-family:"([^"]+)";src:url\("([^"]+)"\);font-weight:([^;}]+);font-stretch:([^;}]+);font-style:([^;}]+);font-display:optional\}/g)]
    .map(([, family, file, weight, stretch, style]) => [file, { family, as: { weight, stretch, style } }]));
  const count = (text: string) => page.split(text).length - 1;
  if (!links.length || count('as="font"') !== links.length || count('@font-face') !== rules.size || links.some((l) => !rules.has(/href="([^"]+)"/.exec(l)![1]))) throw new Error(`launcher pack: the page declares ${count('@font-face')} fonts and asks for ${count('as="font"')}: it writes them otherwise now`);
  // demos/env.contract declares each (`font "Honk-Regular" = "assets/fonts/Honk-Regular.otf"`), and a demo's text or view
  // names it (`font-family="Honk-Regular"`, `family="Allo-Medium"`).
  const { status, stdout, stderr } = spawnSync('git', ['grep', '-E', '(^font |family=)"', rev, '--', 'demos/*.contract'], { cwd: resolve(import.meta.dir, '../../..'), encoding: 'utf8', maxBuffer: 1 << 28 });
  if (status !== 0) throw new Error(`launcher pack: the demos' fonts at ${rev}: git grep: ${stderr?.trim() || `exit ${status}`}`);
  const lines = stdout.split('\n').filter(Boolean).map((l) => /^[^:]+:([^:]+):(.*)$/.exec(l)!).filter(([, , text]) => !/^\s*\/\//.test(text));
  const declared = new Map(lines.flatMap(([, , text]) => [...text.matchAll(/^font "([^"]+)" = "([^"]+)"/g)].map((m) => [m[1], files[m[2].replace(/\.\w+$/, '.woff2')] ?? files[m[2]]])));
  for (const [name, file] of declared) if (!rules.has(file)) throw new Error(`launcher pack: the page declares no font from ${file ?? name}, which demos/env.contract names`);
  const demos = new Map<string, Set<string>>();
  for (const [, path, text] of lines) for (const [, name] of text.matchAll(/family="([^"]+)"/g)) {
    if (!declared.has(name)) continue;
    const slug = /^demos\/([\w-]+)\//.exec(path)?.[1];
    if (!slug) throw new Error(`launcher pack: ${path}, which any demo may draw, uses the font ${name}: which demos need it is not known`);
    demos.set(slug, (demos.get(slug) ?? new Set()).add(declared.get(name)!));
  }
  if (!demos.size) throw new Error(`launcher pack: no demo uses a font of the app's at ${rev}: they name them otherwise now`);
  const used = [...rules].filter(([file]) => [...demos.values()].some((s) => s.has(file)));
  return { links, faces: used.map(([file, { family, as }]) => ({ file, family, as })), demos: [...demos].map(([slug, s]) => [slug, ...[...s].map((file) => rules.get(file)!.family)]) };
}

export function packLauncher(dir: string, rev: string, dry = false): { file: string; script: string } {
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
  const { links, faces, demos } = fonts(dir, files, rev), read = (p: string) => readFileSync(join(dir, p));
  const pictures = paths.map(read), types = faces.map((f) => read(f.file)), pack = Buffer.concat([...pictures, ...types]);
  // launcher-pack.js tells the pack from another page in its place by these first bytes, whatever the file's name says.
  for (const [i, p] of paths.entries()) if (!['RIFF', '\x89PNG'].includes(pictures[i].toString('latin1', 0, 4))) throw new Error(`launcher pack: ${p} is neither WebP nor PNG`);
  for (const [i, f] of faces.entries()) if (!dry && types[i].toString('latin1', 0, 4) !== 'wOF2') throw new Error(`launcher pack: ${f.file} is not WOFF2`);
  const file = `assets/launcher-${createHash('sha256').update(pack).digest('hex').slice(0, 16)}.bin`;
  if (!dry) writeFileSync(join(dir, file), pack);
  const source = readFileSync(resolve(import.meta.dir, 'launcher-pack.js'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').trim();
  if (!source.includes("'__LAUNCHER_PACK__'")) throw new Error('launcher pack: launcher-pack.js lost its placeholder');
  const inline = source.replace("'__LAUNCHER_PACK__'", () => JSON.stringify({
    file, app: `/${script}`, pictures: paths.map((p, i) => [p, pictures[i].length, mediaAssets[p]]), fonts: faces.map((f, i) => [f.family, types[i].length, f.as, f.file]), demos,
  }));
  if (inline.includes('</script')) throw new Error('launcher pack: the script cannot be inlined');
  for (const page of PAGES) {
    const html = links.reduce((h, l) => h.replace(l, ''), readFileSync(join(dir, page), 'utf8'));
    if (html.includes('as="font"')) throw new Error(`launcher pack: ${page} asks for fonts that ${PAGES[0]} does not`);
    const [before, ruled, ...more] = html.split(RULES), after = ruled?.slice(ruled.indexOf('</style>'));
    if (!after || more.length || (before + after).includes('@font-face')) throw new Error(`launcher pack: ${page} declares its fonts otherwise now`);
    if (!dry) writeFileSync(join(dir, page), html.replace(RULES, RULES.replace('>', ' media="not all">')));
  }
  console.log(`launcher pack${dry ? ' (dry run)' : ''}: ${file}: ${paths.length} pictures and the ${faces.length} fonts of ${demos.length} demos, ${Math.round(pack.length / 1024)} KB, one request`);
  return { file, script: inline };
}

if (import.meta.main) {
  const i = process.argv.indexOf('--dry-run'), dist = process.argv[i + 1];
  if (i < 0 || !dist) { console.error('usage: bun tools/demos-web/launcher-pack.ts --dry-run <demos dist>'); process.exit(2); }
  try { packLauncher(resolve(dist), 'HEAD', true); } catch (e) { console.error(`::error::${(e as Error).message}`); process.exitCode = 1; }
}
