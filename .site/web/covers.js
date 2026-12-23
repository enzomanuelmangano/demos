/* The article cards' covers in one request (docs/decisions.md D29). /articles asked for its 26 covers one by one, and
   for all of them again at every return. tools/covers.ts puts them end to end in one file, behind a list of what is in
   it, and writes this script into every built page's head. The file is asked for when a page first has a card; it is
   read as it streams, in the grid's order, and each cover becomes a blob: URL the moment its bytes are in. Until then
   its <img> holds a transparent pixel, and the card shows the ground it always showed there.
   The covers are lazy images, which no browser asks for before the page's next frame: an observer, whose turn comes
   first, is early enough, so nothing of the browser's is wrapped (tools/covers.ts fails the build if they stop being
   lazy). If anything is wrong (no streams, the file missing, cut short, not pictures, silent for 20 s) each cover left
   comes from its own file, whose address the page names as before; without scripts they all do. */
(function () {
  var PACK = '__COVERS__'; // { file, list: the bytes of its list, size: all its bytes }
  var COVER = /^\/assets\/content\/articles\/[^?]+-card\.webp\?v=/;
  var BLANK = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';
  if (!self.fetch || !self.ReadableStream || !self.AbortController || !self.TextDecoder) return;
  // What a cover's address is answered with: '' while it is on its way. Once `listed`, one that is not here is not coming.
  var urls = {}, listed = false, asked = false;
  var wants = new WeakMap(), images = document.getElementsByTagName('img');
  // Every <img> of the page that names a cover, or waits for one, gets it or starts to wait. A live list, so a node
  // the runtime moves, draws again or gives another card is seen like a new one.
  function look() {
    for (var i = 0; i < images.length; i++) {
      var img = images[i], src = img.getAttribute('src') || '';
      if (COVER.test(src)) wants.set(img, src);
      else if (src != BLANK || !wants.has(img)) continue;
      var cover = wants.get(img), now = urls[cover] || (listed && !(cover in urls) ? cover : BLANK);
      if (src != now) img.setAttribute('src', now);
      if (!asked) read();
    }
  }
  function read() {
    asked = true;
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
      for (var cover in urls) if (!urls[cover]) delete urls[cover];
      listed = true;
      stop.abort(); // nothing more of it is wanted (a 404's body is a whole page)
      look();
    }).then(function () { clearTimeout(timer); });
  }
  new MutationObserver(look).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['src'] });
})();
