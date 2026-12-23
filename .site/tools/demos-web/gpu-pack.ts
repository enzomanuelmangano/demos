// The GPU demos' pictures, one file a demo, and the script that serves them from it (docs/decisions.md D28). Applied by
// tools/compose.ts to its copy of the artifact; the Demos app's sources and its iOS build keep their files, and so does
// the deploy: the script falls back to them.
// - The web build serves gpu/images cut in 64 KiB pieces (tools/gpu-images-web.mjs), and a demo's canvas asks for all the
//   pieces of its list as it opens: the `IMAGES` of its Rust source (gpu/src/bytes.rs checks that each surface has one).
//   A pack is one list's pieces end to end, in the order the canvas asks for them.
// - Its name carries its content's hash: compose.ts serves it `immutable`, and a page can never read another build's.
// - Pictures in no list (embedded in the module, or drawn by another way) and in two lists stay as they are.
// - Loud: a gated surface without a list, a picture the build lacks, or pieces cut otherwise fail the compose instead of
//   quietly going back to a request per piece. After a merge that touches the Demos app alone,
//   .github/workflows/site-demos-web.yml tries it on the new artifact:
//   bun tools/demos-web/gpu-pack.ts --dry-run <dist>
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';

const PIECES = 'assets/demos-gpu-images/chunks', PIECE = 64 * 1024; // gpu/src/bytes.rs PREFIX and CHUNK
/** A pack's first bytes, by which gpu-pack.js tells it from another page in its place. */
const MARK = 'GPUPACK\n';
const REPO = resolve(import.meta.dir, '../../..');

/** Each gated surface's pictures, by its source's name, as the sources at `rev` list them. */
function lists(rev: string): [string, string[]][] {
  const git = (...a: string[]) => spawnSync('git', ['-C', REPO, ...a], { encoding: 'utf8', maxBuffer: 1 << 28 }).stdout;
  const gated = git('grep', '-l', '-F', 'gate(IMAGES', rev, '--', 'gpu/src').split('\n').filter((f) => f && !f.endsWith('/bytes.rs'));
  if (gated.length < 10) throw new Error(`gpu pack: ${gated.length} surfaces gate their pictures at ${rev}: they are listed otherwise now`);
  return gated.map((f) => {
    const pictures = [...(/IMAGES: &\[&str\] = &\[([^\]]*)\]/.exec(git('show', f))?.[1] ?? '').matchAll(/"([^"]+)"/g)].map((m) => m[1]);
    if (!pictures.length) throw new Error(`gpu pack: no picture read from the IMAGES of ${f}`);
    return [basename(f, '.rs').replaceAll('_', '-'), pictures];
  });
}

export function packGpu(dir: string, rev: string, dry = false): { files: string[]; script: string } {
  const demos = lists(rev), all = demos.flatMap(([, pictures]) => pictures), shared = new Set(all.filter((p, i) => all.indexOf(p) !== i));
  const packs: [string, [string, number][]][] = [];
  let pieces = 0, bytes = 0;
  for (const [demo, pictures] of demos) {
    const index: [string, number][] = [], parts: Buffer[] = [Buffer.from(MARK, 'latin1')];
    for (const picture of pictures.filter((p) => !shared.has(p))) {
      const files: Buffer[] = [];
      for (let p; existsSync((p = join(dir, PIECES, `${picture}.${files.length}`)));) files.push(readFileSync(p));
      if (!files.length) throw new Error(`gpu pack: ${demo} draws ${picture}, which the build lacks`);
      if (files.some((b, i) => (i < files.length - 1 ? b.length !== PIECE : !b.length || b.length > PIECE))) throw new Error(`gpu pack: ${picture} is not cut in pieces of ${PIECE} bytes`);
      index.push([picture, files.reduce((n, b) => n + b.length, 0)]);
      parts.push(...files);
    }
    if (!index.length) continue;
    const pack = Buffer.concat(parts), file = `assets/gpu-${demo}-${createHash('sha256').update(pack).digest('hex').slice(0, 16)}.bin`;
    if (!dry) writeFileSync(join(dir, file), pack);
    packs.push([file, index]);
    pieces += parts.length - 1;
    bytes += pack.length;
  }
  const source = readFileSync(resolve(import.meta.dir, 'gpu-pack.js'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '').trim();
  if (!source.includes("'__GPU_PACKS__'")) throw new Error('gpu pack: gpu-pack.js lost its placeholder');
  const script = source.replace("'__GPU_PACKS__'", () => JSON.stringify(packs));
  if (script.includes('</script')) throw new Error('gpu pack: the script cannot be inlined');
  console.log(`gpu pack${dry ? ' (dry run)' : ''}: ${packs.length} demos' pictures, one request each: ${pieces} pieces, ${(bytes / 2 ** 20).toFixed(1)} MiB${shared.size ? `; in two lists, left as files: ${[...shared].join(', ')}` : ''}`);
  return { files: packs.map(([file]) => file), script };
}

if (import.meta.main) {
  const i = process.argv.indexOf('--dry-run'), dist = process.argv[i + 1];
  if (i < 0 || !dist) { console.error('usage: bun tools/demos-web/gpu-pack.ts --dry-run <demos dist>'); process.exit(2); }
  try { packGpu(resolve(dist), 'HEAD', true); } catch (e) { console.error(`::error::${(e as Error).message}`); process.exitCode = 1; }
}
