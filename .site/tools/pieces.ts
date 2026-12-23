// The pieces Exact cuts its runtime into, in one script (docs/decisions.md D31). Its build gives each a file of its own,
// and every page asks for all of them as it starts (host/web-js/build.mjs `__EXACT_DEFERRED_CHUNKS__`): 15 requests for
// the site's runtime and 13 for the Demos app's, at every first visit. At compose time, on the composed tree, they become
// one file, each piece in it still run when it is first asked for, and once:
//   import(`./motion-C7UmoTA-.js`)   ->   import(`./pieces-<hash>.js`).then((m)=>m.p7())
// - Every script whose text changes takes a new name. The host serves these names for good, so a name must stand for one
//   text only: a reader who holds yesterday's runtime under today's name would ask for a file that is gone. The entry,
//   the runtime and the content's scripts name each other in a circle, so they share one hash of all their texts.
//   (The Demos app's scripts that patches.ts and optimize.ts rewrote under their old names were asked for again at every
//   visit for that reason. They are among these, and no longer are.) The app's own module, which Exact leaves without a
//   hash (modules/index.js), gets one the same way.
// - Loud: a piece named in any way this file does not know fails the compose, as does a list of pieces that is not there.
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';

const HASHED = /^(.+)-([\w-]{8})\.js$/;
const TEXT = /\.(?:html|js|json|css|txt|xml|webmanifest)$/;
const quoted = '[`\'"]';
// Exact's entry, minified: `for(let e of[`a.js`,…])document.head.append(Object.assign(document.createElement(`link`),{rel:`modulepreload`,…`.
const LIST = new RegExp(`(for\\((?:const|let) \\w+ of ?)(\\[[^\\]]*\\]|\`[^\`]*\`\\.split\\([^)]+\\))(\\)document\\.head\\.append\\(Object\\.assign\\(document\\.createElement\\(${quoted}link${quoted}\\),\\{rel:${quoted}modulepreload${quoted})`, 'g');

const sha = (...parts: string[]) => { const h = createHash('sha256'); for (const p of parts) h.update(p).update('\0'); return h.digest('base64url'); };
const escaped = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Merges the pieces of the build at `dir`. `except`: another build's mount inside it. `changed`: the scripts an earlier
 *  step rewrote under their old names. `unnamed`: files without a hash in their name, to be given one. */
export async function mergePieces(dir: string, { except, changed = [], unnamed = [] }: { except?: string; changed?: string[]; unnamed?: string[] } = {}) {
  const what = relative(process.cwd(), dir) || dir;
  const fail = (why: string): never => { throw new Error(`pieces: ${what}: ${why}`); };
  const paths: string[] = [];
  const walk = (d: string) => {
    for (const n of readdirSync(d)) {
      const p = join(d, n);
      if (n.startsWith('.') || (except && p === except)) continue; // .exact-build.json: the build's own record, as it was built
      if (statSync(p).isDirectory()) walk(p); else if (TEXT.test(n)) paths.push(p);
    }
  };
  walk(dir);
  const texts = new Map(paths.map((p) => [relative(dir, p), readFileSync(p, 'utf8')]));
  const files: Record<string, string> = JSON.parse(texts.get('routes.json') ?? fail('no routes.json')).files;
  const next = new Map<string, string>(); // the texts that changed
  const blank = new Map(unnamed.map((f) => [f, f.replace(/\.js$/, '-00000000.js')])), copies = new Set<string>();
  for (const [f, to] of blank) {
    const text = texts.get(f) ?? fail(`no ${f}`);
    let uses = 0;
    for (const [g, t] of texts) if (g !== 'routes.json' && t.includes(f)) { uses++; texts.set(g, t.replaceAll(f, to)); next.set(g, texts.get(g)!); }
    if (!uses) fail(`nothing asks for ${f}`);
    texts.set(to, text);
    next.set(to, text);
    copies.add(f); // the file keeps its own name too, as the GPU module's do (tools/gpu-names.ts)
  }
  const scripts = [...new Set([...Object.values(files), ...blank.values()])].filter((f) => HASHED.test(f) && texts.has(f));

  // The pieces: the entry's own list.
  const lists = [...texts].flatMap(([f, t]) => [...t.matchAll(LIST)].map((m) => ({ f, list: m[2] })));
  if (lists.length !== 1) fail(`${lists.length} lists of prepared pieces in Exact's scripts, 1 expected`);
  const pieces = [...new Set(lists[0].list.match(/[\w.-]+\.js/g) ?? [])];
  if (pieces.length < 2) fail(`the list of prepared pieces names ${pieces.length}: ${lists[0].list.slice(0, 80)}`);
  for (const p of pieces) if (!scripts.includes(p)) fail(`no script ${p}, which the entry prepares`);

  // One script of them all. What they import that is no piece stays an import: the runtime, and nothing else, or the
  // one request would wait for others.
  const own = new Set(pieces);
  const built = await Bun.build({
    entrypoints: ['pieces'], format: 'esm', target: 'browser', splitting: false, minify: { whitespace: true, syntax: false, identifiers: false },
    plugins: [{
      name: 'pieces', setup(b) {
        b.onResolve({ filter: /.*/ }, (a) => {
          if (a.kind === 'entry-point-build') return { path: 'pieces', namespace: 'pieces' };
          const name = a.path.replace(/^\.\//, '');
          return own.has(name) ? { path: name, namespace: 'pieces' } : { path: a.path, external: true };
        });
        b.onLoad({ filter: /.*/, namespace: 'pieces' }, (a) => ({
          loader: 'js', contents: a.path === 'pieces' ? pieces.map((p, i) => `export const p${i} = () => import('./${p}');`).join('\n') : texts.get(a.path)!,
        }));
      },
    }],
  });
  if (!built.success || built.outputs.length !== 1) fail(`the bundle failed: ${built.logs.join('\n')}`);
  const merged = await built.outputs[0].text();
  const imports = [...new Set([...merged.matchAll(new RegExp(`(?:\\bfrom|\\bimport)\\s*${quoted}([^\`'"]+)${quoted}`, 'g'))].map((m) => m[1].replace(/^\.\//, '')))];
  if (imports.length !== 1 || !/^runtime-/.test(imports[0])) fail(`the pieces import ${imports.join(', ') || 'nothing'}: the runtime alone expected`);

  // Where they are asked for: `import(`./x.js`)` in the other scripts, the entry's list, a page's modulepreload.
  const PACK = 'pieces-00000000.js';
  const asked = new RegExp(`\\bimport\\((${quoted})\\./(${pieces.map(escaped).join('|')})\\1\\)`, 'g');
  const preload = new RegExp(`(<link rel="?modulepreload"?[^>]*href="[^"]*/?)(${pieces.map(escaped).join('|')})(")`, 'g');
  const names = new RegExp(pieces.map(escaped).join('|'));
  for (const p of pieces) { texts.delete(p); rmSync(join(dir, p)); }
  next.set(PACK, merged);
  for (const p of pieces) next.delete(p);
  for (const f of changed) if (scripts.includes(f) && texts.has(f)) next.set(f, texts.get(f)!);
  let calls = 0;
  for (const [f, text] of texts) {
    if (f === 'routes.json' || !names.test(text)) continue;
    let t = text.replace(asked, (_, q, p) => { calls++; return `import(${q}./${PACK}${q}).then((m)=>m.p${pieces.indexOf(p)}())`; })
      .replace(LIST, (_, a, __, c) => `${a}[\`${PACK}\`]${c}`);
    if (f.endsWith('.html')) {
      let first = true;
      t = t.replace(preload, (_, a, __, c) => { const link = first ? a + PACK + c : a + c; first = false; return link; }).replace(/<link rel="?modulepreload"?[^>]*href="[^"]*\/?"[^>]*>\n?/g, (l) => (l.includes('.js') ? l : ''));
    }
    const left = names.exec(t);
    if (left) fail(`${f} names ${left[0]} in a way not known here: …${t.slice(Math.max(0, left.index - 60), left.index + left[0].length + 20)}…`);
    next.set(f, t);
  }
  if (!calls) fail('no script imports a piece');
  for (const [f, t] of next) texts.set(f, t);

  // New names: the scripts whose text changed, and every script that names one of them.
  const all = [...scripts.filter((f) => texts.has(f)), PACK], any = new RegExp(all.map(escaped).join('|'), 'g');
  const named = new Map(all.map((f) => [f, new Set(texts.get(f)!.match(any) ?? [])]));
  const changing = new Set([...next.keys()].filter((f) => named.has(f)));
  for (const f of changing) for (const [g, uses] of named) if (uses.has(f)) changing.add(g); // a Set is walked to its end, what is added on the way too
  const stem = (f: string) => HASHED.exec(f)![1];
  const old = new RegExp([...changing].map(escaped).sort((a, b) => b.length - a.length).join('|'), 'g');
  const plain = (f: string) => texts.get(f)!.replace(old, (n) => `${stem(n)}.js`);
  const circle = sha(...[...changing].sort().map((f) => `${stem(f)}\n${plain(f)}`));
  const renamed = new Map([...changing].map((f) => [f, `${stem(f)}-${sha(circle, stem(f), plain(f)).slice(0, 8)}.js`]));
  const fresh = new Set(renamed.values());
  if (fresh.size !== renamed.size || [...fresh].some((f) => texts.has(f) || files[f])) fail('two scripts under one new name');

  const made = new Set([PACK, ...blank.values()]);
  for (const [f, t] of texts) {
    if (f === 'routes.json' || copies.has(f)) continue;
    const to = renamed.get(f) ?? f, out = t.replace(old, (n) => renamed.get(n)!);
    if (to === f && out === readText(join(dir, f))) continue;
    writeFileSync(join(dir, to), out);
    if (to !== f && !made.has(f)) rmSync(join(dir, f));
  }
  // routes.json `files`: a name the build knows → the file that has it now.
  const routes = JSON.parse(texts.get('routes.json')!);
  for (const [k, f] of Object.entries(files)) {
    if (own.has(f)) delete routes.files[k];
    else if (renamed.has(f)) routes.files[k] = renamed.get(f);
  }
  const file = renamed.get(PACK)!;
  routes.files['pieces.js'] = file;
  for (const [f, to] of blank) routes.files[f] = renamed.get(to);
  const rest = JSON.stringify({ ...routes, files: undefined });
  if (old.test(rest) || names.test(rest)) fail('routes.json names a script outside `files`');
  writeFileSync(join(dir, 'routes.json'), JSON.stringify(routes));
  console.log(`pieces: ${what}: ${pieces.length} of Exact's pieces in ${file} (${Math.round(merged.length / 1024)} KB), asked for in ${calls} places; ${renamed.size} scripts named by their new text`);
  return { file, pieces: pieces.length, renamed };
}

const readText = (p: string) => { try { return readFileSync(p, 'utf8'); } catch { return null; } };
