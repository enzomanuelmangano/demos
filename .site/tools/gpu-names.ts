// The GPU module's files under names that carry their content's hash (docs/decisions.md D31). Exact leaves gpu-glue.js,
// gpu.js, gpu_bg.wasm and shaders/*.wgsl without one, so a browser asks for each again at every visit to a page that
// draws a surface: 16 requests for /apps, the first time and every time. At compose time, on the composed tree:
// - each gets a copy named by its content, which compose.ts serves `immutable`, and what loads them names the copies;
// - the site's shaders travel in one file, as the Demos app's already do (../../app.json's head script).
// The files keep their own names too, for a page that was open while a deploy went out: its names are the last build's,
// and compose.ts answers a name of any earlier build with today's file.
// Loud: whatever is replaced must be there exactly once, so an Exact that loads its files otherwise fails the compose.
import { createHash } from 'node:crypto';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';

const hash = (bytes: Buffer | string) => createHash('sha256').update(bytes).digest('base64url').slice(0, 8);

/** `dir`: a composed build with a GPU module. `shaders`: the site's, which has no bundle of its own yet. */
export function nameGpu(dir: string, { shaders }: { shaders: boolean }): { files: string[]; changed: string[] } {
  const what = relative(process.cwd(), dir) || dir;
  const once = (text: string, from: string, to: string, where: string) => {
    const n = text.split(from).length - 1;
    if (n !== 1) throw new Error(`gpu-names: ${what}: ${where} has ${from.slice(0, 90)} ${n} times, 1 expected: Exact's GPU load changed`);
    return text.replace(from, () => to);
  };
  const read = (f: string) => readFileSync(join(dir, f), 'utf8');
  const files: string[] = [];
  const write = (f: string, bytes: Buffer | string) => {
    const named = f.replace(/\.\w+$/, (ext) => `-${hash(bytes)}${ext}`);
    writeFileSync(join(dir, named), bytes);
    files.push(named);
    return named;
  };

  const wasm = write('gpu_bg.wasm', readFileSync(join(dir, 'gpu_bg.wasm')));
  const gpu = write('gpu.js', once(read('gpu.js'), "'gpu_bg.wasm'", `'${wasm}'`, 'gpu.js'));
  // host/web/gpu-glue.js `loadModule`: the module and its wasm; `loadShaders`: a request a shader.
  let glue = once(read('gpu-glue.js'), 'new URL(`./${stem}.js`, import.meta.url)', `new URL("./${gpu}", import.meta.url)`, 'gpu-glue.js');
  glue = once(glue, 'new URL(`./${stem}_bg.wasm`, import.meta.url)', `new URL("./${wasm}", import.meta.url)`, 'gpu-glue.js');
  let bundle = '';
  if (shaders) {
    const all = Object.fromEntries(readdirSync(join(dir, 'shaders')).filter((f) => f.endsWith('.wgsl')).sort().map((f) => [f.slice(0, -5), read(`shaders/${f}`)]));
    if (!Object.keys(all).length) throw new Error(`gpu-names: ${what}: no shaders`);
    bundle = write('shaders.json', JSON.stringify(all));
    glue = once(glue,
      'return await Promise.all(JSON.parse(module.gpu_shader_names()).map(async (name) => [name, await fetchText(new URL(`./shaders/${name}.wgsl`, import.meta.url), `shaders/${name}.wgsl`, ac ? { signal: ac.signal } : void 0)]));',
      `const all = JSON.parse(await fetchText(new URL("./${bundle}", import.meta.url), "the shaders", ac ? { signal: ac.signal } : void 0));
		return JSON.parse(module.gpu_shader_names()).map((name) => {
			if (typeof all[name] !== "string") throw new Error(\`${bundle} has no shader \${name}\`);
			return [name, all[name]];
		});`, 'gpu-glue.js');
  }
  const glueFile = write('gpu-glue.js', glue);

  // The runtime asks for the glue by its name.
  const askers = readdirSync(dir).filter((f) => f.endsWith('.js') && /[`'"]gpu-glue\.js[`'"]/.test(read(f)));
  if (askers.length !== 1) throw new Error(`gpu-names: ${what}: ${askers.join(', ') || 'no script'} asks for gpu-glue.js, 1 script expected`);
  writeFileSync(join(dir, askers[0]), read(askers[0]).replace(/([`'"])gpu-glue\.js\1/g, (_, q) => `${q}${glueFile}${q}`));

  if (shaders) {
    // /apps asks for them from its head (tools/gpu-preloads.ts).
    const page = 'apps/index.html', html = read(page), list = /\[\["\/gpu-glue\.js",.*?\]\]/.exec(html)?.[0];
    if (!list) throw new Error(`gpu-names: ${page} no longer preloads the GPU module (tools/gpu-preloads.ts)`);
    writeFileSync(join(dir, page), html.replace(list, () => JSON.stringify([[`/${glueFile}`, ''], [`/${gpu}`, ''], [`/${wasm}`, 'fetch'], [`/${bundle}`, 'fetch']])));
  } else {
    // The Demos app's head script answers the shaders from one file, asked for beside the wasm.
    const path = 'assets/demos-gpu-images/chunks/shaders.wgsl';
    bundle = write(path, read(path));
    for (const page of ['index.html', 'shell.html']) {
      let html = once(read(page), `'${path}'`, `'${bundle}'`, page);
      html = once(html, 'W=/\\/gpu_bg\\.wasm$/', `W=/\\/${wasm.replace('.', '\\.')}$/`, page);
      writeFileSync(join(dir, page), once(html, "F(u,{cache:'no-cache'})", 'F(u)', page));
    }
  }
  console.log(`gpu-names: ${what}: ${files.join(', ')}`);
  return { files, changed: askers };
}
