/* A GPU demo's pictures in one request (docs/decisions.md D28). Not part of the Demos app: tools/compose.ts writes it
   inline into the /demos/app/ artifact's HTML, before every script but the launcher's (launcher-pack.js), with the
   packs' names and indexes (tools/demos-web/gpu-pack.ts).
   A GPU demo's canvas asks for all its pictures as it opens, in pieces of 64 KiB, eight at a time (gpu/src/bytes.rs, the
   host's gpu-assets.js): up to 98 requests a demo, again at each visit. Here the first piece asked for starts the demo's
   one file, read as it streams, and each piece is answered the moment its bytes are in: the file holds them in the order
   the canvas asks. An ask given up (the host gives each try 5 s) ends alone and loses nothing: the file goes on, and the
   next try finds what came meanwhile.
   - A file stops when its demo is closed (the last ask given up before its 5 s; else 2 s after it), when its page is left,
     or when the line drops. The next piece asked for starts it again where it stopped, as a range; after a drop, the
     pieces still waiting do too, a second later, then after 2, 4, 8 and 16.
   - The bytes are let go 30 s after the last ask: the canvas keeps the pictures it has whole (bytes.rs STORE). A demo closed
     on the way and opened after that asks for those it lacks: the range starts at the first of them.
   - A tap on a demo's icon starts its file at once, beside the GPU module if that is still on its way: its canvas asks
     only when the module runs. It is not stopped for want of asks for 15 s.
   - The file missing, something else in its place, ended without one piece more and not for the line, refused by a line
     that carries all else, not one piece more in half a minute without a line, or silent for 20 s with pieces waiting:
     what it did not bring comes from the pieces' own files, which stay deployed. */
(function () {
  const PACKS = '__GPU_PACKS__'; // [[file, [[picture, bytes], …]], …]
  const PIECE = 65536, MARK = 'GPUPACK\n', TRY = 4500, SILENCE = 20000, IDLE = 2000, KEPT = 30000, LOST = 30000;
  const base = new URL('.', document.baseURI).href, ask = window.fetch;
  const packs = [], packed = new Map(); // a piece's address → { pack, from, to }: its place in its pack
  for (const [file, pictures] of PACKS) {
    // bytes: the file's, here between `from` and `got`, or null. load: the download adding to them, { at: where it
    // started, heard, stop }, or null. waits: the asks not answered yet. lost: since when the line brings nothing, or 0;
    // pause: until it is tried again.
    const pack = { file, size: MARK.length, bytes: null, from: 0, got: 0, load: null, waits: new Set(), timer: 0, tapped: 0, lost: 0, pause: 1000, failed: false };
    packs.push(pack);
    for (const [picture, size] of pictures) {
      const address = `${base}assets/demos-gpu-images/chunks/${picture.split('/').map(encodeURIComponent).join('/')}`; // as the host writes it
      for (let at = 0; at < size; at += PIECE) {
        const from = pack.size;
        pack.size += Math.min(PIECE, size - at);
        packed.set(`${address}.${at / PIECE}`, { pack, from, to: pack.size });
        pack.piece ??= `${address}.0`;
      }
    }
  }

  const hold = (pack, from) => { pack.bytes = new Uint8Array(pack.size); pack.from = pack.got = from; };
  const found = (pack) => { pack.lost = 0; pack.pause = 1000; };
  const letGo = (pack) => { pack.bytes = null; pack.from = pack.got = 0; found(pack); };
  const give = (pack) => {
    for (const wait of [...pack.waits]) if (wait.to <= pack.got) {
      pack.waits.delete(wait);
      wait.answer(new Response(pack.bytes.subarray(wait.from, wait.to), { headers: { 'content-type': 'application/octet-stream' } }));
    }
  };
  // One timer a pack: its file silent with pieces waiting, or wanted by nobody; stopped or whole, its bytes let go.
  const watch = (pack) => {
    const { load, waits } = pack, now = performance.now();
    // Silence counts from the last bytes, whatever is asked for and given up meanwhile.
    const due = !load ? now + KEPT : waits.size ? load.heard + SILENCE : Math.max(now + IDLE, pack.tapped + 15000);
    clearTimeout(pack.timer);
    pack.timer = setTimeout(() => {
      if (!load) letGo(pack);
      else if (performance.now() > due + 1000) { load.heard = performance.now(); watch(pack); } // late: the page was frozen (a phone's other app), and hears first
      else if (waits.size) fail(pack);
      else stop(pack);
    }, due - now);
  };
  const stop = (pack) => {
    const { load } = pack;
    pack.load = null;
    load?.stop.abort(); // nothing more of it is wanted (a 404's body is a whole page)
    watch(pack);
  };
  const fail = (pack) => {
    pack.failed = true;
    stop(pack);
    for (const wait of pack.waits) wait.own();
    pack.waits.clear();
  };
  const read = async (pack, load) => {
    // A range past the browser's cache: that may hold the file compressed, and would cut the compressed bytes.
    const answer = await ask(base + pack.file, { signal: load.stop.signal, ...(load.at && { headers: { range: `bytes=${load.at}-` }, cache: 'no-store' }) });
    if (pack.load !== load) return;
    if (!answer.ok) throw new Error(`gpu pack: ${answer.status}`);
    const length = answer.headers.get('content-length');
    if (answer.status === 206 && length && Number(length) !== pack.size - load.at) throw new Error('gpu pack: another range');
    if (load.at && answer.status !== 206) hold(pack, 0); // the whole file instead of its end
    const reader = answer.body.getReader();
    while (pack.got < pack.size) {
      const { done, value } = await reader.read();
      if (pack.load !== load) return;
      if (done) throw new Error(`gpu pack: ended at ${pack.got} of ${pack.size} bytes`);
      pack.bytes.set(value, pack.got);
      pack.got += value.length;
      load.heard = performance.now();
      if (pack.got - load.at >= PIECE || pack.got === pack.size) found(pack);
      // A network's filter may answer with a page of its own, and a 200.
      if (!pack.from && pack.got >= MARK.length && String.fromCharCode(...pack.bytes.subarray(0, MARK.length)) !== MARK) {
        letGo(pack);
        throw new Error('gpu pack: something else in its place');
      }
      if (pack.got === pack.size) pack.load = null;
      if (pack.waits.size || !pack.load) { give(pack); watch(pack); }
    }
  };
  const start = (pack) => {
    if (!pack.bytes) {
      const first = Math.min(...[...pack.waits].map((wait) => wait.from)); // none, for a tap: Infinity, from the start
      hold(pack, first > MARK.length && first < pack.size ? first : 0);
    }
    const load = pack.load = { at: pack.got, heard: performance.now(), stop: new AbortController() };
    read(pack, load).catch((e) => {
      if (pack.load !== load) return; // stopped, by `stop` or `fail`
      const now = performance.now(), since = pack.lost ||= now;
      // Not a piece more, and not for the line: this file. Or tried enough.
      if (pack.got - load.at < PIECE && (!(e instanceof TypeError) || now - since > LOST)) return fail(pack);
      stop(pack);
      // The line, or a network that refuses this one file? The second time, a piece's own tells.
      if (since < now) ask(pack.piece).then(({ ok }) => { if (ok && pack.lost === since && !pack.load) fail(pack); }, () => {});
      // Not at once: a browser stops the file as the reader leaves the page or loads it again, while the page is still
      // there, and it asked for the file again, or for up to 98 pieces, on its way out. A second later that page is gone,
      // or, on a slow line, still waiting for the next one (launcher-pack.js).
      setTimeout(() => { if (!pack.load && pack.waits.size) start(pack); }, pack.pause); // unless asked for again meanwhile
      pack.pause = Math.min(pack.pause * 2, 16000);
    });
    watch(pack);
  };

  window.fetch = function (input, init) {
    const piece = packed.get(input instanceof URL ? input.href : input), own = () => ask.apply(this, arguments);
    // The host's own ask: an address, and a signal at most.
    if (!piece || Object.keys(init ?? {}).some((key) => key !== 'signal')) return own();
    const { pack, from, to } = piece, signal = init?.signal, here = pack.bytes && from >= pack.from && to <= pack.got;
    if (!here && (pack.failed || (pack.bytes && from < pack.from))) return own(); // the file will not bring it
    return new Promise((answer, reject) => {
      if (signal?.aborted) return reject(signal.reason);
      const wait = { from, to, answer, own: () => answer(own()) }, asked = performance.now();
      signal?.addEventListener('abort', () => {
        if (!pack.waits.delete(wait)) return;
        reject(signal.reason);
        // Given up at its 5 s, it is asked for again at once; before them, its canvas closed.
        if (!pack.waits.size) performance.now() - asked < TRY ? stop(pack) : watch(pack);
      }, { once: true });
      pack.waits.add(wait);
      if (here) give(pack);
      else if (!pack.load) return start(pack);
      watch(pack);
    });
  };
  addEventListener('click', (e) => {
    const slug = e.target instanceof Element && e.target.closest('[data-testid^="icon-"]')?.dataset.testid.slice(5);
    const pack = slug && navigator.gpu && packs.find(({ file }) => file.slice(0, -21) === `assets/gpu-${slug}`); // less -<16 hex>.bin
    if (!pack || pack.bytes || pack.load || pack.failed) return;
    pack.tapped = performance.now();
    start(pack);
  }, { capture: true });
  // Chrome does not keep for the back button a page that goes on receiving: left, its files stop; shown again, go on.
  addEventListener('pagehide', (e) => { if (e.persisted) for (const pack of packs) if (pack.load) stop(pack); });
  addEventListener('pageshow', (e) => { if (e.persisted) for (const pack of packs) if (pack.waits.size && !pack.load) { found(pack); start(pack); } });
})();
