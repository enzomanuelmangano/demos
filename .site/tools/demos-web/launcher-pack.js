/* The launcher's pictures, and the fonts its demos draw text with, in one request (docs/decisions.md D27, D31). Not part
   of the Demos app: tools/compose.ts writes it inline into the /demos/app/ artifact's HTML, first in the head, with the
   pack's name and index (tools/demos-web/launcher-pack.ts).
   The launcher loads the icons of all its pages at once, and mounts them all again behind each demo it opens. As files
   that was 107 requests a visit (a sandboxed frame has no HTTP cache in Chrome, D18), and 107 more at every open in
   Safari's engine once the tab had shown the app before: it revalidates a remounted image then. Here one file is read
   as it streams, the first page's icons first, and each picture becomes a blob: URL the moment its bytes are in. An
   <img> given a packed path gets that URL; before its bytes are in it makes no request, draws nothing and answers as a
   loading image does (`src`, `currentSrc`, `complete`, no `load`). Only <img>, and only those exact paths of this app.
   A file the line drops, or that goes silent, is asked for again from the first picture that is not in: a second later,
   then after 2, 4, 8 and 16. When it cannot be had (it is missing, something else is in its place, a try ends without one
   picture more and not for the line, or the line carries all but this file) every picture still waiting, and any asked
   for later, loads from its own file, which stays deployed.
   The fonts come last, and are the page's once read. The page's rules for them are off (the host asks for every font a
   rule names as it starts) and serve when the pack cannot be had. A demo drawn before they are in, at its own address or
   opened from the launcher on a slow line, asks for its own ahead of them, each from its own file. */
(function () {
  // { file, app: the app's own script, pictures: [[path, bytes, hash], …], fonts: [[family, bytes, descriptors, path], …],
  //   demos: [[slug, its fonts' families…], …] }
  const PACK = '__LAUNCHER_PACK__', index = [...PACK.pictures, ...PACK.fonts];
  const FONT = 'font/woff2', TYPES = { RIFF: 'image/webp', '\x89PNG': 'image/png', wOF2: FONT }, SILENCE = 25000; // by a file's first bytes
  // One transparent pixel, what a waiting <img> holds: with no source at all, every browser outlines its box.
  const BLANK = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';
  const base = new URL('.', document.baseURI), packed = new Map(); // either name of a picture's file → the one with its hash
  for (const [path, , hash] of PACK.pictures) { const named = path.replace(/\.\w+$/, `-${hash}$&`); packed.set(path, named).set(named, named); }
  const urls = new Map(), waiting = new Map(); // path → blob: URL; <img> → { path, value, over, end }: what it waits for
  let from = 0, next = 0; // the next file to come, and where it starts
  let started = false, failed = false, line = null, timer = 0, wake = () => {}; // line: stops the try under way; wake: ends the pause before the next

  const image = HTMLImageElement.prototype, { cloneNode } = Node.prototype;
  const { getAttribute, setAttribute, removeAttribute } = Element.prototype;
  const { src, currentSrc, complete, decode } = Object.getOwnPropertyDescriptors(image);
  // The packed path a source names: relative to the app, or absolute (modules/web/index.js resolves its own).
  const pathOf = (value) => {
    const at = value.indexOf('assets/'), before = value.slice(0, at), path = value.slice(at);
    return at >= 0 && packed.has(path) && ['', './', base.pathname, base.href].includes(before) ? packed.get(path) : null;
  };
  const stop = (el) => { waiting.get(el)?.end(); waiting.delete(el); };
  // The blank has loaded, the picture has not: nobody hears that `load` (Firefox may send it with the picture on its way).
  const quiet = (e) => { if (waiting.has(e.currentTarget) || currentSrc.get.call(e.currentTarget) === BLANK) e.stopImmediatePropagation(); };
  const write = (el, value) => {
    const path = pathOf(value), url = urls.get(path);
    stop(el);
    if (url) { if (getAttribute.call(el, 'src') !== url) setAttribute.call(el, 'src', url); return; }
    if (path === null || failed) return setAttribute.call(el, 'src', path === null ? value : base.href + path); // one name, so one request
    const wait = { path, value };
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
  method('cloneNode', function (deep) { const copy = cloneNode.call(this, deep), wait = waiting.get(this); if (wait) write(copy, wait.value); return copy; });
  // The launcher decodes its icons ahead as it mounts them, and waits for no answer: a waiting one once its bytes are in.
  method('decode', function () { const wait = waiting.get(this); return wait ? wait.over.then(() => this.decode()) : decode.value.call(this); });
  Object.defineProperty(image, 'complete', { ...complete, get() { return !waiting.has(this) && complete.get.call(this); } });
  Object.defineProperty(image, 'currentSrc', { ...currentSrc, get() { return waiting.has(this) ? '' : currentSrc.get.call(this); } });
  Object.defineProperty(image, 'src', {
    ...src,
    get() { const wait = waiting.get(this); return wait ? new URL(wait.value, base).href : src.get.call(this); },
    set(value) { write(this, String(value)); },
  });

  // Silent for 25 s with pictures waiting, or fonts to come (a stuck connection): a try that ended. A slow line has long
  // silences of its own, when the app asks for its GPU files (2 MB) and the host sends those first. The page waits longer
  // than two of them for the app's `ready` (app.contract, 60 s). Late, the page was frozen (a phone's other app): that is
  // the line's.
  const watch = () => {
    const due = performance.now() + SILENCE + 1000;
    clearTimeout(timer);
    timer = waiting.size || next >= PACK.pictures.length ? setTimeout(() => line.abort(performance.now() > due ? new TypeError('launcher pack: frozen') : undefined), SILENCE) : 0;
  };
  // The fonts from their own files. An `optional` one that comes this late is never drawn (Chrome, Firefox).
  const own = () => {
    const rules = document.querySelector('style[data-exact-faces]');
    if (rules.media === 'all') return;
    rules.textContent = rules.textContent.replaceAll('font-display:optional', 'font-display:swap');
    rules.media = 'all';
  };
  const arrived = ([name, , more], bytes) => {
    const type = TYPES[String.fromCharCode(...bytes.subarray(0, 4))];
    // A network's filter may answer with a page of its own, and a 200.
    if (!type) throw new Error(`launcher pack: something else where ${name} should be`);
    const url = URL.createObjectURL(new Blob([bytes], { type })), path = packed.get(name);
    if (type === FONT) return void new FontFace(name, `url(${url})`, more).load().then((face) => document.fonts.add(face)).catch(own).finally(() => URL.revokeObjectURL(url));
    urls.set(path, url);
    for (const [el, wait] of [...waiting]) if (wait.path === path) write(el, wait.value);
  };
  const load = async () => {
    if (started) return;
    started = true;
    const bytes = new Uint8Array(index.reduce((n, [, size]) => n + size, 0));
    const read = async () => {
      line = new AbortController();
      watch();
      // Low: after the app's other scripts, where the host heeds priorities. A range past the browser's cache: that may
      // hold the file compressed, and would cut the compressed bytes.
      const answer = await fetch(base.href + PACK.file, { priority: 'low', signal: line.signal, ...(from && { headers: { range: `bytes=${from}-` }, cache: 'no-store' }) });
      const length = answer.headers.get('content-length');
      if (!answer.ok) throw new Error(`launcher pack: ${answer.status}`);
      if (answer.status === 206 && length && Number(length) !== bytes.length - from) throw new Error('launcher pack: another range');
      const reader = answer.body.getReader();
      for (let got = answer.status === 206 ? from : 0; next < index.length;) {
        const { done, value } = await reader.read();
        if (done) throw new Error(`launcher pack: ended at ${got} of ${bytes.length} bytes`);
        bytes.set(value, got);
        got += value.length;
        for (let end; next < index.length && got >= (end = from + index[next][1]); next++, from = end) arrived(index[next], bytes.subarray(from, end));
        watch();
      }
    };
    // The line that dropped the file, or a network that refuses this one file? The next picture's own tells, or font's.
    const alone = () => {
      const [name, , , path = packed.get(name)] = index[next];
      line = new AbortController();
      watch();
      return fetch(base.href + path, { signal: line.signal }).then(({ ok }) => ok, () => false);
    };
    for (let pause = 1000; next < index.length;) {
      const had = next;
      try { await read(); } catch (e) {
        if (line.signal.aborted) e = line.signal.reason; // Safari's engine gives an error of its own instead
        line.abort(); // nothing more of it is wanted (a 404's body is a whole page)
        if (next > had) pause = 1000;
        else if (!(e instanceof TypeError) || pause > 16000 || (pause > 1000 && await alone())) break; // not the line's: this file, or silence; or tried enough
        // Not at once: a browser stops the file as the reader leaves the page or loads it again, while the page is still
        // there, and it asked for up to 295 icons on its way out. A second later that page is gone, or, on a slow line,
        // still waiting for the next one: Safari refuses every download meanwhile, and keeps the page for the back button.
        await new Promise((go) => { wake = () => { pause = 500; go(); }; setTimeout(go, pause); });
        pause *= 2;
      }
    }
    clearTimeout(timer);
    failed = next < index.length;
    dispatchEvent(new Event('launcherpack')); // the line is free: files.js asks for the GPU module
    if (!failed) return;
    for (const [el, { value }] of [...waiting]) write(el, value);
    own();
  };
  for (const back of ['pageshow', 'online']) addEventListener(back, () => wake());
  // Where the launcher is the page, as soon as the app's own script is in: the host shares the line equally between
  // what it sends, so the script comes alone and the app starts no later, and the pack travels while that script runs.
  // Elsewhere (a demo's own address), and at the latest here too, when a picture is first asked for.
  if (location.pathname === base.pathname) new PerformanceObserver((list, all) => {
    if (list.getEntries().some((e) => e.name.endsWith(PACK.app))) { all.disconnect(); load(); }
  }).observe({ type: 'resource', buffered: true });
  // A demo's own fonts, those the pack has not brought yet. Not `optional`, as their rules say: Safari's engine and Firefox
  // draw such a face's text in Times while it loads.
  const asked = new Set(), ahead = (slug) => {
    const its = PACK.demos.find(([name]) => name === slug) ?? [];
    for (const [family, , as, path] of failed ? [] : PACK.fonts.slice(Math.max(0, next - PACK.pictures.length))) if (its.includes(family) && !asked.has(family)) {
      const face = new FontFace(family, `url(${base.href + path})`, as);
      asked.add(family);
      document.fonts.add(face);
      face.load().catch(() => {});
    }
  };
  if (location.pathname !== base.pathname) ahead(location.pathname.split('/').pop());
  addEventListener('click', ({ target }) => ahead(target.closest?.('[data-testid^="icon-"]')?.dataset.testid.slice(5)), true);
})();
