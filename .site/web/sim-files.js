/* The framed Demos app's big files, from this page's HTTP cache (docs/decisions.md D32; the frame's side is
   tools/demos-web/files.js). The frame is sandboxed, so in Chrome it has no cache of its own; it asks here, by message,
   for a file of its app, and gets its bytes on the port it sent, as they come. Only the Demos frame of this page is
   heard, and only for the app's public, content-named packs and GPU module. */
(function () {
  var BIG = /^(?:gpu_bg-[\w-]{8}\.wasm|assets\/(?:launcher|gpu-[a-z0-9-]+)-[0-9a-f]{16}\.bin)$/;
  addEventListener('message', function (e) {
    var ask = e.data, port = e.ports[0];
    if (!ask || ask.demos !== 'file' || !port || !BIG.test(ask.path)) return;
    var ours = Array.prototype.some.call(document.querySelectorAll('iframe[title="Demos"]'), function (f) { return f.contentWindow === e.source; });
    if (!ours) return;
    var stop = new AbortController();
    port.onmessage = function () { stop.abort(); port.close(); };
    port.postMessage({ heard: true });
    fetch('/demos/app/' + ask.path, { signal: stop.signal, priority: ask.priority === 'low' ? 'low' : 'auto' }).then(function (answer) {
      if (!answer.ok) throw new Error(String(answer.status));
      port.postMessage({ open: true, type: answer.headers.get('content-type') || '' });
      var reader = answer.body.getReader();
      return (function more() {
        return reader.read().then(function (part) {
          if (part.done) return port.postMessage({ end: true });
          port.postMessage(part.value);
          return more();
        });
      })();
    }).catch(function () { if (!stop.signal.aborted) port.postMessage({ failed: true }); });
  });
})();
