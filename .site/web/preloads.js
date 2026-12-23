/* The code of the page a reader is about to open (docs/decisions.md D24, D30). Written by tools/preloads.ts into every
   built page's head, with the build's chunk names in place of the placeholder.
   The content is one module a page (tools/gen-content.ts): the article cards, each article, each doc, each demo post.
   Exact fetches such a chunk when a render asks for it. This fetches it as the reader reaches for the link to its page:
   the pointer over it, its focus, a touch or a press on it. A finger gives no notice before it lands, so on a touch
   screen the links in view when the page has loaded and is idle are fetched too, three at most. Nothing else is: each
   is a request, and few links are followed. A demo post's is left to the render: three posts in all link to another. */
(function () {
  var C = '__REACTIIVE_CHUNKS__';
  if (typeof C === 'string' || !document.head) return;
  // The content chunk a page at `path` runs.
  var need = function (path) {
    var p = path.replace(/\/+$/, '') || '/', m = /^\/(articles|docs)\/([^/]+)$/.exec(p);
    return m ? C[m[1]][m[2]] : p === '/articles' || /^\/series\/[^/]+$/.test(p) ? C.cards : null;
  };
  var asked = {};
  asked[need(location.pathname)] = 1;
  var warm = function (link, low) {
    var f = link && link.origin === location.origin && need(link.pathname);
    if (!f || asked[f]) return false;
    asked[f] = 1;
    var l = document.createElement('link');
    l.rel = 'modulepreload';
    if (low) l.fetchPriority = 'low';
    l.href = '/' + f;
    document.head.appendChild(l);
    return true;
  };
  var reach = function (e) { warm(e.target && e.target.closest && e.target.closest('a[href]')); };
  ['pointerover', 'focusin', 'touchstart', 'pointerdown'].forEach(function (t) { addEventListener(t, reach, { capture: true, passive: true }); });
  if (!window.matchMedia || !matchMedia('(hover: none)').matches) return;
  var idle = function () {
    var links = document.querySelectorAll('a[href]');
    for (var i = 0, n = 0; i < links.length && n < 3; i++) {
      var r = links[i].getBoundingClientRect();
      if (r.width && r.bottom > 0 && r.top < innerHeight && r.right > 0 && r.left < innerWidth && warm(links[i], true)) n++;
    }
  };
  var later = function () { if (window.requestIdleCallback) requestIdleCallback(idle, { timeout: 1500 }); else setTimeout(idle, 300); };
  if (document.readyState === 'complete') later(); else addEventListener('load', later, { once: true });
})();
