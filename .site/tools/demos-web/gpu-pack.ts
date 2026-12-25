// The GPU demos' pictures, one file a demo, and the script that serves them from it (docs/decisions.md D28). Applied by
// tools/compose.ts to its copy of the artifact; the Demos app's sources and its iOS build keep their files, and so does
// the deploy: the script falls back to them.
// - The web build serves gpu/images cut in 64 KiB pieces (tools/gpu-images-web.mjs), and a demo's canvas asks for all the
//   pieces of its list as it opens: the `IMAGES` of its Rust source (gpu/src/bytes.rs checks that each surface has one).
//   A pack is one list's pieces end to end, in the order the canvas asks for them. What a surface asks for only once it
//   needs it is a pack of its own, a picture each (its `LATER` list: `<demo>-later-1`, …).
// - A picture with a lighter version for the web (gpu/images-web, under the same path) is cut from that one.
// - Its name carries its content's hash: compose.ts serves it `immutable`, and a page can never read another build's.
// - Pictures in no list (embedded in the module, or drawn by another way) and in two lists stay as they are.
// - Loud: a source that draws pictures and gates them in another way, a list that is not plain names, each once, or a
//   picture whose pieces are not its source's bytes fail the compose instead of quietly going back to a request per piece.
//   After a merge that touches the Demos app alone, .github/workflows/site-demos-web.yml tries it on the new artifact:
//   bun tools/demos-web/gpu-pack.ts --dry-run <dist>
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';

const PIECES = 'assets/demos-gpu-images/chunks', PIECE = 64 * 1024; // gpu/src/bytes.rs PREFIX and CHUNK
/** A pack's first bytes, by which gpu-pack.js tells it from another page in its place. */
const MARK = 'GPUPACK\n';
const REPO = resolve(import.meta.dir, '../../..');

const git = (...a: string[]) => {
  const { status, stdout, stderr } = spawnSync('git', ['-C', REPO, ...a], { encoding: 'utf8', maxBuffer: 1 << 28 });
  if (status !== 0) throw new Error(`gpu pack: git ${a.join(' ')}: ${stderr?.trim() || `exit ${status}`}`);
  return stdout;
};

/** Each gated surface's pictures, by its source's name, as the sources at `rev` list them. */
function lists(rev: string): [string, string[]][] {
  // Every source with a picture (`image!`) or a word of `gate`, however it is called; bytes.rs defines both.
  const sources = git('grep', '-l', '-E', '(^|[^[:alnum:]_])(gate([^[:alnum:]_]|$)|image!)', rev, '--', 'gpu/src').split('\n').filter((f) => f && !f.endsWith('/bytes.rs'));
  const found = sources.flatMap((f): [string, string[]][] => {
    const source = git('show', f).replace(/\/\*[\s\S]*?\*\//g, '').replace(/\/\/.*$/gm, ''), gates = source.match(/\bgate\b/g)?.length ?? 0;
    if (!gates && !source.includes('image!')) return []; // in a comment alone
    const list = /\bconst IMAGES: &\[&str\] = &\[([\s\S]*?)\];/.exec(source)?.[1];
    if (!list || gates !== 1 || !/\bgate\(\s*IMAGES\s*,/.test(source)) throw new Error(`gpu pack: ${f} does not gate a \`const IMAGES: &[&str]\` of its own with one \`gate(IMAGES, …)\``);
    const names = (listed: string) => listed.split(',').map((name) => name.trim()).filter(Boolean).map((name) => {
      if (!/^"[^"\\]+"$/.test(name)) throw new Error(`gpu pack: ${f} lists ${name}, which is not a picture's name`);
      return name.slice(1, -1);
    });
    const pictures = names(list), after = /\bconst LATER: &\[&str\] = &\[([\s\S]*?)\];/.exec(source)?.[1], later = after ? names(after) : [];
    if (!pictures.length) throw new Error(`gpu pack: ${f} lists no picture`);
    if (new Set([...pictures, ...later]).size !== pictures.length + later.length) throw new Error(`gpu pack: ${f} lists a picture twice`);
    const demo = basename(f, '.rs').replaceAll('_', '-');
    return [[demo, pictures], ...later.map((picture, i): [string, string[]] => [`${demo}-later-${i + 1}`, [picture]])];
  });
  if (!found.length) throw new Error(`gpu pack: no surface gates its pictures at ${rev}: they arrive in another way now`);
  return found;
}

export function packGpu(dir: string, rev: string, dry = false): { files: string[]; script: string } {
  const demos = lists(rev), all = demos.flatMap(([, pictures]) => pictures), shared = new Set(all.filter((p, i) => all.indexOf(p) !== i));
  // Each picture as committed (`git ls-tree -l`: mode, type, hash, size, a tab, path): the build cuts it as it is.
  const tree = (folder: string) => git('ls-tree', '-r', '-l', '-z', rev, '--', folder).split('\0').filter(Boolean).map((line): [string, { blob: string; size: number }] => {
    const [entry, path] = line.split('\t'), [, , blob, size] = entry.split(/ +/);
    return [path.slice(folder.length + 1), { blob, size: Number(size) }];
  });
  const committed = new Map([...tree('gpu/images'), ...tree('gpu/images-web')]); // the lighter version last: it is the one cut
  const packs: [string, [string, number][]][] = [];
  let pieces = 0, bytes = 0;
  for (const [demo, pictures] of demos) {
    const index: [string, number][] = [], parts: Buffer[] = [Buffer.from(MARK, 'latin1')];
    for (const picture of pictures.filter((p) => !shared.has(p))) {
      const source = committed.get(picture);
      if (!source?.size) throw new Error(`gpu pack: ${demo} draws ${picture}, which gpu/images lacks at ${rev}`);
      const { size } = source, hash = createHash('sha1').update(`blob ${size}\0`); // as git names a file by its content
      for (let at = 0; at < size; at += PIECE) {
        const file = join(dir, PIECES, `${picture}.${at / PIECE}`), piece = existsSync(file) ? readFileSync(file) : null;
        if (piece?.length !== Math.min(PIECE, size - at)) throw new Error(`gpu pack: ${file} ${piece ? `has ${piece.length} bytes, not ${Math.min(PIECE, size - at)}` : 'is missing from the build'}`);
        hash.update(piece);
        parts.push(piece);
      }
      if (hash.digest('hex') !== source.blob) throw new Error(`gpu pack: the pieces of ${picture} are not its bytes at ${rev}`);
      index.push([picture, size]);
    }
    if (!index.length) continue;
    const pack = Buffer.concat(parts), file = `assets/gpu-${demo}-${createHash('sha256').update(pack).digest('hex').slice(0, 16)}.bin`;
    if (!dry) writeFileSync(join(dir, file), pack);
    packs.push([file, index]);
    pieces += parts.length - 1;
    bytes += pack.length;
  }
  const template = readFileSync(resolve(import.meta.dir, 'gpu-pack.js'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').trim();
  if (!template.includes("'__GPU_PACKS__'")) throw new Error('gpu pack: gpu-pack.js lost its placeholder');
  const script = template.replace("'__GPU_PACKS__'", () => JSON.stringify(packs));
  if (script.includes('</script')) throw new Error('gpu pack: the script cannot be inlined');
  console.log(`gpu pack${dry ? ' (dry run)' : ''}: ${packs.length} demos' pictures, one request each: ${pieces} pieces, ${(bytes / 2 ** 20).toFixed(1)} MiB${shared.size ? `; in two lists, left as files: ${[...shared].join(', ')}` : ''}`);
  return { files: packs.map(([file]) => file), script };
}

if (import.meta.main) {
  const i = process.argv.indexOf('--dry-run'), dist = process.argv[i + 1];
  if (i < 0 || !dist) { console.error('usage: bun tools/demos-web/gpu-pack.ts --dry-run <demos dist>'); process.exit(2); }
  try { packGpu(resolve(dist), 'HEAD', true); } catch (e) { console.error(`::error::${(e as Error).message}`); process.exitCode = 1; }
}
