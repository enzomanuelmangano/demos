#!/usr/bin/env bun
// Compares the <head> of every route (and the root files) of the old site with ours: tags and attributes,
// order-insensitive; JSON-LD as parsed JSON. Exit 1 when a built route differs.
//
//   bun tools/parity/head-diff.ts [--ours dist] [--ours-url http://localhost:3000] [--route /demos]... [--strict]
//                                 [--generated] [--refresh [--live <the old site's address>]]
// --generated compares the old head with what tools/seo/metadata.ts produces, whether or not the page is built yet.
//
// Ours is read from a built tree (default dist, after tools/seo/postbuild.ts) or fetched from --ours-url. A route with
// no built page is skipped (listed), or an error with --strict.
// The old site's side ("live" below) is in .content/head-live.json: the old site has not changed since the cutover
// (2026-11-27), and asking it for every page cost 174 requests at every build of this one. --refresh asks it again and
// writes the file, unless it answered a page with an error; with --route it asks for those pages alone and writes nothing.
// --live is for --refresh.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { allPages, headTags, htmlFile, livePath, renderTags, type PageMetadata } from '../seo/metadata.ts';
import { jsonLd, jsonLdScript } from '../seo/jsonld.ts';
import { DEMOS_APP_DESCRIPTION, DEMOS_DESCRIPTION, OG, SITE_URL, loadDemoPosts } from '../seo/site.ts';
import { manifestJson, robotsTxt, rssXml, sitemapXml } from '../seo/feeds.ts';

const site = resolve(import.meta.dir, '../..');
const args = process.argv.slice(2);
const opt = (n: string) => { const i = args.indexOf(n); return i < 0 ? undefined : args[i + 1]; };
const live = (opt('--live') ?? 'https://reactiive-io-reactiive.vercel.app').replace(/\/$/, '');
const oursDir = resolve(site, opt('--ours') ?? 'dist');
const oursUrl = opt('--ours-url')?.replace(/\/$/, '');
const strict = args.includes('--strict');
const generated = args.includes('--generated');
const only = args.flatMap((a, i) => (args[i - 1] === '--route' ? [a] : []));
const KEPT = join(site, '.content/head-live.json'), refresh = args.includes('--refresh');
type Kept = { status: number; body: string };
const kept: Record<string, Kept> = refresh ? {} : JSON.parse(readFileSync(KEPT, 'utf8'));

/** Differences that are the framework's, not the page's, and are accepted (each with its reason). */
const IGNORE: { test: (key: string) => boolean; why: string }[] = [
  { test: (k) => k.includes('name=next-size-adjust'), why: 'Next.js internal marker' },
  { test: (k) => k.startsWith('meta|') && k.includes('|name=exact-state'), why: "Exact's own (cc6cd760): where its runtime keeps the page's saved values" },
  { test: (k) => k.startsWith('meta|') && k.includes('|data-exact-theme=canvas|name=theme-color'), why: "Exact's own (cc6cd760): the page's background once more, after the page's three theme-color tags, which a browser reads first" },
];
const ignored = (key: string) => IGNORE.find((i) => i.test(key));

/** A page's head without its scripts, styles and fallbacks. */
function bare(html: string): string {
  const cut = html.search(/<\/head>|<div id="exact-root"|<body/);
  return html.slice(0, cut < 0 ? html.length : cut).replace(/<script[\s\S]*?<\/script>/g, '').replace(/<style[\s\S]*?<\/style>/g, '').replace(/<noscript>[\s\S]*?<\/noscript>/g, '');
}
/** What is kept of an old page: what headOf reads of it. A root file is kept whole. */
const reduced = (path: string, body: string) => (/\.\w+$/.test(path) ? body
  : [...(bare(body).match(/<title>[^<]*<\/title>|<(?:meta|link)\b[^>]*>/g) ?? []), '</head>', ...(body.match(/<script type="application\/ld\+json"[^>]*>[\s\S]*?<\/script>/g) ?? [])].join('\n'));
/** A path that was never asked for has no answer (status 0), which is not the old site's 404. */
async function oldSite(path: string): Promise<Kept> {
  if (refresh) {
    const r = await fetch(live + path, { headers: { 'user-agent': 'head-diff (parity check)' } });
    kept[path] = { status: r.status, body: reduced(path, await r.text()) };
  }
  return kept[path] ?? { status: 0, body: '' };
}
async function ours(path: string, file: string): Promise<string | undefined> {
  if (generated) { const m = allPages().find((p) => p.path === (path === '/this-page-does-not-exist' ? '/404' : path))!; const ld = jsonLd(m); return `<head>${renderTags(headTags(m))}${ld ? jsonLdScript(ld) : ''}</head>`; }
  if (oursUrl) { const r = await fetch(oursUrl + path); return r.ok || r.status === 404 ? await r.text() : undefined; }
  const f = join(oursDir, file);
  return existsSync(f) ? readFileSync(f, 'utf8') : undefined;
}

const decode = (s: string) => s.replace(/&#x27;/g, "'").replace(/&#39;/g, "'").replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&');
function attrsOf(tag: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const m of tag.matchAll(/([^\s=<>/"']+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?/g)) {
    if (m.index === 0 || ['meta', 'link', 'script'].includes(m[1])) continue;
    out[m[1].toLowerCase() === 'charset' ? 'charset' : m[1]] = decode(m[2] ?? m[3] ?? m[4] ?? '');
  }
  return out;
}
/** A tag as one comparable key; the URL query of an icon is a cache-buster (Next hashes the file). */
function keyOf(name: string, a: Record<string, string>): string {
  const b = { ...a };
  if (name === 'link' && b.rel === 'icon' && b.href) b.href = b.href.replace(/\?.*$/, '');
  return `${name}|${Object.keys(b).sort().map((k) => `${k}=${b[k]}`).join('|')}`;
}
type Head = { tags: Map<string, number>; ld: string[] };
function headOf(html: string): Head {
  const ld = [...html.matchAll(/<script type="application\/ld\+json"[^>]*>([\s\S]*?)<\/script>/g)].map((m) => JSON.stringify(JSON.parse(m[1])));
  const head = bare(html);
  const tags = new Map<string, number>();
  const add = (k: string) => tags.set(k, (tags.get(k) ?? 0) + 1);
  const title = /<title>([^<]*)<\/title>/.exec(head);
  if (title) add(`title|${decode(title[1])}`);
  for (const m of head.matchAll(/<(meta|link)\b[^>]*>/g)) {
    const a = attrsOf(m[0]);
    // not part of the page's identity: resource hints and Exact's / Next's own plumbing
    if (m[1] === 'link' && ['preload', 'modulepreload', 'stylesheet', 'prefetch', 'dns-prefetch', 'preconnect'].includes(a.rel)) continue;
    add(keyOf(m[1], a));
  }
  tags.delete('meta|charset=utf-8');
  return { tags, ld: ld.sort() };
}
/** D23: the pages whose description and share-card alt are deliberately not live's. */
const OWN_COPY: Record<string, { description: string; alt: string }> = {
  '/demos': { description: DEMOS_DESCRIPTION, alt: OG.demos.alt },
  '/demos-app': { description: DEMOS_APP_DESCRIPTION, alt: DEMOS_APP_DESCRIPTION },
};
/** The three description tags (name=description, og:description, twitter:description). */
const DESCRIPTIONS = /\|(name=description|property=og:description|name=twitter:description)(\||$)/;
function expectedLive(m: PageMetadata, l: Head): Head {
  // /demos and /demos-app have their own copy (owner, 2026-11-24, docs/decisions.md D23: "100+ animations built with
  // Exact, Rust and WebGPU"), not live's: live's description tags and card alt are rewritten to ours, nothing else.
  const own = OWN_COPY[m.path];
  if (own) {
    const tags = new Map<string, number>();
    for (const [k, n] of l.tags) {
      const key = DESCRIPTIONS.test(k) ? k.replace(/content=[^|]*/, `content=${own.description}`) : /\|property=og:image:alt(\||$)/.test(k) ? k.replace(/content=[^|]*/, `content=${own.alt}`) : k;
      tags.set(key, (tags.get(key) ?? 0) + n);
    }
    return { tags, ld: l.ld };
  }
  // The demo posts (D25) have no rewrite: their tags and JSON-LD are live's to the letter.
  return l;
}
function diffHeads(l: Head, o: Head): string[] {
  const out: string[] = [];
  for (const [k, n] of l.tags) if ((o.tags.get(k) ?? 0) < n && !ignored(k)) out.push(`  - missing in ours: ${k}`);
  for (const [k, n] of o.tags) if ((l.tags.get(k) ?? 0) < n && !ignored(k)) out.push(`  + extra in ours:   ${k}`);
  if (l.ld.join('\n') !== o.ld.join('\n')) out.push(`  ~ JSON-LD differs\n      live: ${l.ld.join(' ; ').slice(0, 400)}\n      ours: ${o.ld.join(' ; ').slice(0, 400)}`);
  return out;
}

let failed = 0, ok = 0;
const skipped: string[] = [];
const report = (label: string, lines: string[]) => { if (lines.length) { failed++; console.log(`FAIL ${label}\n${lines.join('\n')}`); } else { ok++; console.log(`ok   ${label}`); } };

for (const m of allPages()) {
  if (only.length && !only.includes(m.path)) continue;
  const lp = livePath(m.path);
  const [l, o] = [await oldSite(lp), await ours(m.path === '/404' ? '/this-page-does-not-exist' : m.path, htmlFile(m.path))];
  const want = m.path === '/404' ? 404 : 200;
  if (o === undefined) { if (strict) report(m.path, ['  not built']); else skipped.push(m.path); continue; }
  // A page new on this site: the live site answers 404 for it until the site goes live; nothing to compare.
  if (m.newPage && l.status === 404) { console.log(`new  ${m.path} (not on the live site yet)`); continue; }
  const lines = l.status === want ? diffHeads(expectedLive(m, headOf(l.body)), headOf(o)) : [l.status ? `  live answers ${l.status}, expected ${want}` : `  ${lp} is not in ${KEPT.slice(site.length + 1)}: run with --refresh`];
  report(m.path, lines);
}

// The root files, as text (sitemap, robots, rss: as written; manifest: as JSON).
const files: [string, string, (s: string) => string][] = [
  ['/robots.txt', robotsTxt(), (s) => s],
  ['/sitemap.xml', sitemapXml(), (s) => s.replace(/<lastmod>[^<]*<\/lastmod>/g, (x) => x)],
  ['/rss.xml', rssXml(), (s) => s],
  ['/manifest.json', manifestJson(), (s) => JSON.stringify(JSON.parse(s))],
];
for (const [path, generated, norm] of files) {
  if (only.length) continue;
  const l = await oldSite(path);
  const built = oursUrl ? await ours(path, path.slice(1)) : existsSync(join(oursDir, path.slice(1))) ? readFileSync(join(oursDir, path.slice(1)), 'utf8') : undefined;
  const text = built ?? generated;
  const a = norm(l.body.trim()).split('\n'), b = norm(text.trim()).split('\n');
  const lines: string[] = [];
  if (path === '/sitemap.xml' || path === '/rss.xml') {
    // Items present on both sides compare as lines; a page the port leaves out (NOT_PORTED) is named, not hidden.
    const locs = (s: string) => [...s.matchAll(/<(?:loc|link)>([^<]*)<\/(?:loc|link)>/g)].map((x) => x[1]);
    const [la, lb] = [new Set(locs(l.body)), new Set(locs(text))];
    for (const u of la) if (!lb.has(u)) lines.push(`  - not in ours: ${u}`);
    // The demo posts are listed by ours only (live left them out; D25): named, accepted, and all must be there.
    if (path === '/sitemap.xml') for (const d of loadDemoPosts()) { const u = `${SITE_URL}/demos/${d.slug}`; if (lb.has(u)) lb.delete(u); else lines.push(`  - demo post not listed: ${u}`); }
    // So are the pages new on this site (metadata.ts newPage), until the live site has them.
    if (path === '/sitemap.xml') for (const p of allPages().filter((p) => p.newPage)) { const u = `${SITE_URL}${p.path}`; if (lb.has(u)) { if (!la.has(u)) lb.delete(u); } else lines.push(`  - new page not listed: ${u}`); }
    for (const u of lb) if (!la.has(u)) lines.push(`  + only in ours: ${u}`);
    if (!lines.length && locs(l.body).filter((u) => la.has(u)).join() !== locs(text).filter((u) => la.has(u)).join()) lines.push('  ~ same URLs, different order');
    if (!lines.length && path === '/rss.xml') { const x = a.filter((s, i) => s !== b[i]); if (x.length) lines.push(`  ~ ${x.length} lines differ, first: ${x[0]}`); }
  } else {
    a.forEach((s, i) => { if (s !== b[i]) lines.push(`  ~ line ${i + 1}: live ${JSON.stringify(s)} ours ${JSON.stringify(b[i])}`); });
    if (b.length > a.length) lines.push('  + ours has more lines');
  }
  report(`${path}${built === undefined ? ' (generator output; not in the built tree)' : ''}`, lines);
}
const errors = Object.entries(kept).filter(([, { status }]) => ![200, 404].includes(status));
if (refresh && errors.length) console.log(`not written: the old site answered ${errors.map(([path, { status }]) => `${path} ${status}`).join(', ')}`);
else if (refresh && !only.length) writeFileSync(KEPT, `${JSON.stringify(Object.fromEntries(Object.entries(kept).sort(([a], [b]) => (a < b ? -1 : 1))), null, 1)}\n`);
console.log(`\n${ok} ok, ${failed} different${skipped.length ? `, ${skipped.length} not built (skipped): ${skipped.join(' ')}` : ''}`);
process.exit(failed ? 1 : 0);
