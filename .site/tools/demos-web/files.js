/* The framed app's big files, sooner and once (docs/decisions.md D32). Not part of the Demos app: tools/compose.ts writes
   it inline into the /demos/app/ artifact's HTML, before every script that asks for them.
   - Through the page: in Chrome a sandboxed frame has no HTTP cache (D18), so each visit to /demos downloaded the GPU
     module (2.5 MB), the launcher's pack (0.9 MB) and each GPU demo's pictures (up to 5.5 MB) again. The page around it
     has a cache: it is asked for them by message (web/sim-files.js) and sends their bytes as they come. A page that does
     not answer within 1.5 s is not asked again; what it cannot fetch, the frame fetches itself. A range (a file resumed) is the frame's own.
   - Ahead: the GPU module was asked for when a demo opened, or by the app itself some 5 to 15 s after its launcher showed
     (its `warm` canvas). It is now asked for as soon as the launcher's pack is in, and the host's own ask is given that
     download: the same bytes, sooner. */
(function () {
  const MODULE = '__GPU_MODULE__'; // [the wasm, the scripts that load it, …]
  const BIG = /^(?:gpu_bg-[\w-]{8}\.wasm|assets\/(?:launcher|gpu-[a-z0-9-]+)-[0-9a-f]{16}\.bin)$/;
  const base = new URL('.', document.baseURI).href, ask = window.fetch;
  let framed = window.parent !== window && self.origin === 'null';
  let ahead = null, asked = false; // asked: the module, by the host or ahead of it

  // Read at once whether or not anybody reads it yet: a browser stops a download whose bytes nobody takes.
  const eager = (answer) => {
    if (!answer.ok || !answer.body) return answer;
    const reader = answer.body.getReader();
    const body = new ReadableStream({
      start(out) {
        (async () => {
          for (;;) {
            const { done, value } = await reader.read();
            if (done) return out.close();
            out.enqueue(value);
          }
        })().catch((e) => out.error(e));
      },
      cancel: (why) => reader.cancel(why),
    });
    return new Response(body, { headers: { 'content-type': answer.headers.get('content-type') ?? '' } });
  };
  const viaPage = (path, init, own) => new Promise((answer, reject) => {
    const { port1: port, port2 } = new MessageChannel(), signal = init?.signal;
    let out = null, over = false;
    const end = (tell) => {
      if (over) return false;
      over = true;
      clearTimeout(timer);
      signal?.removeEventListener('abort', abort);
      if (tell) port.postMessage('stop');
      port.close();
      return true;
    };
    const abort = () => { if (end(true)) out ? out.error(signal.reason) : reject(signal.reason); };
    const timer = setTimeout(() => { if (end(true)) { framed = false; answer(own()); } }, 1500);
    port.onmessage = ({ data }) => {
      if (over) return;
      if (data instanceof Uint8Array) out.enqueue(data);
      else if (data.heard) clearTimeout(timer);
      else if (data.open) {
        const body = new ReadableStream({ start(c) { out = c; }, cancel() { end(true); } });
        answer(new Response(body, { headers: { 'content-type': data.type } }));
      } else if (data.end) { if (end()) out.close(); }
      else if (end()) out ? out.error(new TypeError('the page lost the file')) : answer(own()); // as a dropped line does
    };
    signal?.addEventListener('abort', abort, { once: true });
    window.parent.postMessage({ demos: 'file', path, priority: init?.priority }, new URL(location.href).origin, [port2]);
  });

  window.fetch = function (input, init) {
    const href = input instanceof URL ? input.href : typeof input === 'string' ? new URL(input, base).href : '';
    const path = href.startsWith(base) ? href.slice(base.length) : '', own = () => ask.apply(this, arguments);
    if (!BIG.test(path) || Object.keys(init ?? {}).some((key) => key !== 'signal' && key !== 'priority')) return own();
    if (init?.signal?.aborted) return Promise.reject(init.signal.reason);
    const get = () => (framed ? viaPage(path, init, own) : own());
    if (path === MODULE[0]) asked = true;
    if (path !== MODULE[0] || !ahead) return get();
    const first = ahead;
    ahead = null;
    return first.then((answer) => (answer.ok ? answer : get()), get);
  };

  addEventListener('launcherpack', async () => {
    if (!navigator.gpu || navigator.connection?.saveData) return;
    // WebGPU without a GPU to give (an old driver, a virtual machine) would never run the module.
    if (!(await navigator.gpu.requestAdapter().catch(() => null)) || asked) return;
    for (const script of MODULE.slice(1)) document.head.append(Object.assign(document.createElement('link'), { rel: 'modulepreload', href: base + script }));
    const module = window.fetch(base + MODULE[0]).then(eager); // through the app's own fetch, which asks for the shaders beside it
    module.catch(() => {});
    ahead = module;
  }, { once: true });
})();
