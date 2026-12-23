/* The article cards' covers in one request (docs/decisions.md D29). /articles asked for its 26 covers one by one, and
   for all of them again at every return. tools/covers.ts puts them end to end in one file, behind a list of what is in
   it, and writes this script into every built page's head. The file is asked for when a page draws the grid of every
   article; it is read as it streams, in the grid's order, and each cover becomes a blob: URL the moment its bytes are
   in. A series' few covers come from their own files, but for those this file has given the document already.
   A cover's <img> keeps the address the page gave it, and gets what to draw in `srcset`, which a browser takes over
   `src`: a transparent pixel while the cover is on its way (the card shows the ground it always showed there), then the
   blob: URL. So the runtime, which writes every `src` again when it starts, changes nothing: with the blob: URL in
   `src`, Safari's engine asked for all 26 covers there and then.
   The covers are lazy images, which no browser asks for before the page's next frame: an observer, whose turn comes
   first, is early enough, so nothing of the browser's is wrapped (tools/covers.ts fails the build if they stop being
   lazy). If anything is wrong (no streams, the file missing, cut short, silent for 20 s, a network's page in its place)
   each cover left comes from its own file, as all of them do without scripts, or in a browser that knows no lazy
   images. */
(function () {
  var PACK = '__COVERS__'; // { file, list: the bytes of its list, size: all its bytes }
  var COVER = /^\/assets\/content\/articles\/[^?]+-card\.webp\?v=/;
  var BLANK = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';
  if (!self.fetch || !self.ReadableStream || !self.AbortController || !self.TextDecoder || !('loading' in HTMLImageElement.prototype)) return;
  // What a cover's address is answered with: '' while it is on its way. Once `listed`, one that is not here is not coming.
  var urls = {}, listed = false, asked = false;
  var ours = new WeakSet(), images = document.getElementsByTagName('img');
  // Every <img> of the page that names a cover gets it, or starts to wait. A live list, so a node the runtime moves,
  // draws again or gives another card is seen like a new one. One that shows its cover from its own file stays.
  function look() {
    for (var i = 0; i < images.length; i++) {
      var img = images[i], cover = img.getAttribute('src') || '', now = '';
      if (COVER.test(cover)) {
        var waits = !!img.closest('[data-motion~=every-article]');
        if (waits && !asked) ask();
        if (asked && (ours.has(img) || !img.complete || !img.naturalWidth)) now = urls[cover] || (waits && (!listed || cover in urls) ? BLANK : '');
      } else if (!ours.has(img)) continue;
      if (now == (img.getAttribute('srcset') || '')) continue;
      if (now) { ours.add(img); img.setAttribute('srcset', now); }
      else { ours.delete(img); img.removeAttribute('srcset'); }
    }
  }
  function ask() {
    // A reader who saves data gets the covers scrolled to, each from its own file.
    if (navigator.connection && navigator.connection.saveData) return;
    asked = true;
    // Chrome draws the page of a link the pointer rests on, ahead of a click that may not come: not for that.
    if (document.prerendering) document.addEventListener('prerenderingchange', read, { once: true });
    else read();
  }
  function read() {
    var stop = new AbortController(), timer = 0;
    function heard() { clearTimeout(timer); timer = setTimeout(function () { stop.abort(); }, 20000); }
    heard();
    fetch(PACK.file, { signal: stop.signal }).then(function (answer) {
      if (!answer.ok) throw new Error('covers: ' + answer.status);
      var reader = answer.body.getReader(), bytes = new Uint8Array(PACK.size), got = 0, from = PACK.list, list = [];
      return (function more() {
        return reader.read().then(function (part) {
          if (part.done) throw new Error('covers: cut short');
          bytes.set(part.value, got);
          got += part.value.length;
          heard();
          if (!listed && got >= PACK.list) {
            list = JSON.parse(new TextDecoder().decode(bytes.subarray(0, PACK.list))); // [[address, bytes], …]
            list.forEach(function (c) { urls[c[0]] = ''; });
            listed = true;
          }
          for (; list.length && got >= from + list[0][1]; from += list.shift()[1]) {
            urls[list[0][0]] = URL.createObjectURL(new Blob([bytes.subarray(from, from + list[0][1])], { type: 'image/webp' }));
          }
          look();
          if (got < PACK.size) return more();
        });
      })();
    }).catch(function () {
      stop.abort(); // nothing more of it is wanted (a 404's body is a whole page)
      // A second later: a browser stops the file when the reader leaves the page, which then asked for its covers.
      setTimeout(function () {
        for (var cover in urls) if (!urls[cover]) delete urls[cover];
        listed = true;
        look();
      }, 1000);
    }).then(function () { clearTimeout(timer); });
  }
  new MutationObserver(look).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['src'] });
})();
