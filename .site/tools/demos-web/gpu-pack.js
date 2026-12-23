/* A GPU demo's pictures in one request (docs/decisions.md D28). Not part of the Demos app: tools/compose.ts writes it
   inline into the /demos/app/ artifact's HTML, before every script but the launcher's (launcher-pack.js), with the
   packs' names and indexes (tools/demos-web/gpu-pack.ts).
   A GPU demo's canvas asks for all its pictures as it opens, in pieces of 64 KiB, eight at a time (gpu/src/bytes.rs, the
   host's gpu-assets.js): up to 98 requests a demo, again at each visit. Here the first piece asked for starts the demo's
   one file, read as it streams, and each piece is answered the moment its bytes are in: the file holds them in the order
   the canvas asks. An ask given up (the host gives each try 5 s) ends alone and loses nothing: the file goes on, and the
   next try finds what came meanwhile.
   - A demo closed on the way: nobody waits for 2 s, and the file stops. Opened again, it starts again.
   - All in, the bytes are let go 30 s after the last ask: the canvas keeps its own (bytes.rs STORE).
   - The file missing, cut short, something else in its place, or silent for 20 s with pieces waiting: they, and any asked
     for later, come from their own files, which stay deployed. */
(function () {
  const PACKS = '__GPU_PACKS__'; // [[file, [[picture, bytes], …]], …]
  const PIECE = 65536, MARK = 'GPUPACK\n', SILENCE = 20000, IDLE = 2000, KEPT = 30000;
  const base = new URL('.', document.baseURI).href, ask = window.fetch;
  const packed = new Map(); // a piece's address → { pack, from, to }: its place in its pack
  for (const [file, pictures] of PACKS) {
    // waits: the asks not answered yet. load: the download, { bytes, got, heard, stop }, until its bytes are let go.
    const pack = { file, size: MARK.length, waits: new Set(), load: null, timer: 0, failed: false };
    for (const [picture, size] of pictures) for (let at = 0; at < size; at += PIECE) {
      const from = pack.size;
      pack.size += Math.min(PIECE, size - at);
      packed.set(`${base}assets/demos-gpu-images/chunks/${picture}.${at / PIECE}`, { pack, from, to: pack.size });
    }
  }

  const give = ({ load, waits }) => {
    for (const wait of [...waits]) if (wait.to <= load.got) {
      waits.delete(wait);
      wait.answer(new Response(load.bytes.subarray(wait.from, wait.to), { headers: { 'content-type': 'application/octet-stream' } }));
    }
  };
  // One timer a pack: silent with pieces waiting, nobody waiting, or all in and nobody asking.
  const watch = (pack) => {
    const { load, waits } = pack, whole = load.got === pack.size, now = performance.now();
    // Silence counts from the last bytes, whatever is asked for and given up meanwhile.
    const due = whole ? now + KEPT : waits.size ? load.heard + SILENCE : now + IDLE;
    clearTimeout(pack.timer);
    pack.timer = setTimeout(() => {
      if (whole) pack.load = null;
      else if (performance.now() < due + 1000) load.stop.abort();
      else { load.heard = performance.now(); watch(pack); } // late: the page was frozen (a phone's other app), and hears first
    }, due - now);
  };
  const read = async (pack, load) => {
    const answer = await ask(base + pack.file, { signal: load.stop.signal });
    if (!answer.ok) throw new Error(`gpu pack: ${answer.status}`);
    const reader = answer.body.getReader();
    while (load.got < pack.size) {
      const { done, value } = await reader.read();
      if (done) throw new Error(`gpu pack: ended at ${load.got} of ${pack.size} bytes`);
      load.bytes.set(value, load.got);
      load.got += value.length;
      load.heard = performance.now();
      // A network's filter may answer with a page of its own, and a 200.
      if (load.got >= MARK.length && String.fromCharCode(...load.bytes.subarray(0, MARK.length)) !== MARK) throw new Error('gpu pack: something else in its place');
      if (pack.waits.size || load.got === pack.size) { give(pack); watch(pack); }
    }
  };
  const start = (pack) => {
    const load = pack.load = { bytes: new Uint8Array(pack.size), got: 0, heard: performance.now(), stop: new AbortController() };
    read(pack, load).catch(() => {
      // Not when it was stopped with nobody waiting (its demo closed): opened again, the file starts again.
      pack.failed = !load.stop.signal.aborted || pack.waits.size > 0;
      load.stop.abort(); // nothing more of it is wanted (a 404's body is a whole page)
      clearTimeout(pack.timer);
      pack.load = null;
      for (const wait of pack.waits) wait.own();
      pack.waits.clear();
    });
  };

  window.fetch = function (input, init) {
    const piece = packed.get(input instanceof URL ? input.href : input), own = () => ask.apply(this, arguments);
    // The host's own ask: an address, and a signal at most.
    if (!piece || piece.pack.failed || Object.keys(init ?? {}).some((key) => key !== 'signal')) return own();
    const { pack, from, to } = piece, signal = init?.signal;
    return new Promise((answer, reject) => {
      if (signal?.aborted) return reject(signal.reason);
      const wait = { from, to, answer, own: () => answer(own()) };
      signal?.addEventListener('abort', () => {
        if (!pack.waits.delete(wait)) return;
        reject(signal.reason);
        if (!pack.waits.size) watch(pack);
      }, { once: true });
      pack.waits.add(wait);
      if (!pack.load) start(pack);
      give(pack);
      watch(pack);
    });
  };
})();
