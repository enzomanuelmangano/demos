/* The launcher's pictures in one request (docs/decisions.md D27). Not part of the Demos app: tools/compose.ts writes it
   inline into the /demos/app/ artifact's HTML, first in the head, with the pack's name and index
   (tools/demos-web/launcher-pack.ts).
   The launcher loads the icons of all its pages at once, and mounts them all again behind each demo it opens. As files
   that was 107 requests a visit (a sandboxed frame has no HTTP cache in Chrome, D18), and 107 more at every open in
   Safari's engine once the tab had shown the app before: it revalidates a remounted image then. Here one file is read as
   it streams, the first page's icons first, and each picture becomes a blob: URL the moment its bytes are in. An <img>
   given a packed path gets that URL; before its bytes are in it makes no request, draws nothing and answers as a loading
   image does (`src`, `currentSrc`, `complete`, no `load`). Only <img>, and only those exact paths of this app. If the
   pack fails, is not pictures or goes silent, every picture still waiting, and any asked for later, loads from its own
   file, which stays deployed. */
(function () {
  const PACK = '__LAUNCHER_PACK__'; // { file, app: the app's own script, index: [[path, bytes], …] }
  const TYPES = { webp: ['image/webp', 'RIFF'], png: ['image/png', '\x89PNG'] }, SILENCE = 45000; // type, first bytes
  // One transparent pixel, what a waiting <img> holds: with no source at all, every browser outlines its box.
  const BLANK = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';
  const base = new URL('.', document.baseURI), packed = new Set(PACK.index.map(([path]) => path));
  const urls = new Map(), waiting = new Map(); // path → blob: URL; <img> → { path, over, end }: what it waits for
  const cancel = new AbortController();
  let started = false, failed = false, timer = 0;

  const image = HTMLImageElement.prototype, { cloneNode } = Node.prototype;
  const { getAttribute, setAttribute, removeAttribute } = Element.prototype;
  const { src, currentSrc, complete, decode } = Object.getOwnPropertyDescriptors(image);
  // The packed path a source names: relative to the app, or absolute (modules/web/index.js resolves its own).
  const pathOf = (value) => {
    const at = value.indexOf('assets/'), before = value.slice(0, at), path = value.slice(at);
    return at >= 0 && packed.has(path) && ['', './', base.pathname, base.href].includes(before) ? path : null;
  };
  const stop = (el) => { waiting.get(el)?.end(); waiting.delete(el); };
  // The blank has loaded, the picture has not: nobody hears that `load` (Firefox may send it with the picture on its way).
  const quiet = (e) => { if (waiting.has(e.currentTarget) || currentSrc.get.call(e.currentTarget) === BLANK) e.stopImmediatePropagation(); };
  const write = (el, value) => {
    const path = pathOf(value), url = urls.get(path);
    stop(el);
    if (url) { if (getAttribute.call(el, 'src') !== url) setAttribute.call(el, 'src', url); return; }
    if (path === null || failed) return setAttribute.call(el, 'src', value);
    const wait = { path };
    wait.over = new Promise((end) => { wait.end = end; });
    waiting.set(el, wait);
    el.addEventListener('load', quiet, true);
    setAttribute.call(el, 'src', BLANK);
    load();
    if (!timer) watch();
  };
  const method = (name, value) => Object.defineProperty(image, name, { value, configurable: true, writable: true });
  method('setAttribute', function (name, value) { return name === 'src' ? write(this, String(value)) : setAttribute.call(this, name, value); });
  method('removeAttribute', function (name) { if (name === 'src') stop(this); return removeAttribute.call(this, name); });
  method('cloneNode', function (deep) { const copy = cloneNode.call(this, deep), wait = waiting.get(this); if (wait) write(copy, wait.path); return copy; });
  // The launcher decodes its icons ahead as it mounts them, and waits for no answer: a waiting one once its bytes are in.
  method('decode', function () { const wait = waiting.get(this); return wait ? wait.over.then(() => this.decode()) : decode.value.call(this); });
  Object.defineProperty(image, 'complete', { ...complete, get() { return !waiting.has(this) && complete.get.call(this); } });
  Object.defineProperty(image, 'currentSrc', { ...currentSrc, get() { return waiting.has(this) ? '' : currentSrc.get.call(this); } });
  Object.defineProperty(image, 'src', {
    ...src,
    get() { const wait = waiting.get(this); return wait ? base.href + wait.path : src.get.call(this); },
    set(value) { write(this, String(value)); },
  });

  // Silent for 45 s with pictures waiting (a stuck connection): given up. A slow line has long silences of its own, when
  // the app asks for its GPU files (2 MB) and the host sends those first. The page waits longer than this for the
  // app's `ready` (app.contract, 60 s).
  const watch = () => {
    clearTimeout(timer);
    timer = waiting.size ? setTimeout(() => cancel.abort(), SILENCE) : 0;
  };
  const arrived = (path, bytes) => {
    const [type, first] = TYPES[path.slice(path.lastIndexOf('.') + 1)];
    // A network's filter may answer with a page of its own, and a 200.
    if (String.fromCharCode(...bytes.subarray(0, 4)) !== first) throw new Error(`launcher pack: ${path} is not ${type}`);
    urls.set(path, URL.createObjectURL(new Blob([bytes], { type })));
    for (const [el, wait] of [...waiting]) if (wait.path === path) write(el, path);
  };
  const read = async () => {
    // Low: after the app's other scripts, where the host heeds priorities.
    const answer = await fetch(base.href + PACK.file, { priority: 'low', signal: cancel.signal });
    if (!answer.ok) throw new Error(`launcher pack: ${answer.status}`);
    const reader = answer.body.getReader(), bytes = new Uint8Array(PACK.index.reduce((n, [, size]) => n + size, 0));
    for (let got = 0, from = 0, next = 0; next < PACK.index.length;) {
      const { done, value } = await reader.read();
      if (done) throw new Error(`launcher pack: ended at ${got} of ${bytes.length} bytes`);
      bytes.set(value, got);
      got += value.length;
      for (let end; next < PACK.index.length && got >= (end = from + PACK.index[next][1]); next++, from = end) arrived(PACK.index[next][0], bytes.subarray(from, end));
      watch();
    }
  };
  const load = () => {
    if (started) return;
    started = true;
    read().catch(() => {
      failed = true;
      cancel.abort(); // nothing more of it is wanted (a 404's body is a whole page)
      for (const [el, { path }] of [...waiting]) write(el, path);
    }).finally(() => clearTimeout(timer));
  };
  // Where the launcher is the page, as soon as the app's own script is in: the host shares the line equally between
  // what it sends, so the script comes alone and the app starts no later, and the pack travels while that script runs.
  // Elsewhere (a demo's own address), and at the latest here too, when a picture is first asked for.
  if (location.pathname === base.pathname) new PerformanceObserver((list, all) => {
    if (list.getEntries().some((e) => e.name.endsWith(PACK.app))) { all.disconnect(); load(); }
  }).observe({ type: 'resource', buffered: true });
})();
