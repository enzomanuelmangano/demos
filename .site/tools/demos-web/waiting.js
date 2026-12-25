/* A demo on its way (docs/decisions.md D32). Not part of the Demos app: tools/compose.ts writes it inline into the
   /demos/app/ artifact's HTML.
   A GPU demo shows nothing of its canvas until the GPU module and its pictures are in: on a slow line, an empty screen
   for seconds that looked broken. A canvas that has waited a moment gets a picture of its own first frame behind it
   (tools/first-frames.ts, some 10 kB), asked for only then, until it draws. A ring turns in the middle of one that goes
   on waiting: at once if it has no picture, else after a second and a half, as the picture does not answer to a touch.
   The host keeps such a canvas hidden, or without a size before the module is in (gpu-glue.js).
   Looks after a tap, a key or an address, and while a canvas waits: nothing runs while a demo does. */
(function () {
  if (!navigator.gpu) return;
  const FRAMES = '__FIRST_FRAMES__'; // { slug: [the framed phone's picture, a phone's], … }: their hashes, or 0
  const SHAPES = [420 / 912, 393 / 690], base = new URL('assets/first-frames/', document.baseURI).href;
  const PICTURE = 60, AFTER = 500, AFTER_PICTURE = 1500, LOOK = 50, QUIET = 3000, GIVE_UP = 90000;
  let timer = 0, until = 0, since = 0, ring = null, behind = null; // behind: { canvas, box: its own element, seen }
  const pending = (canvas) => canvas.style.visibility === 'hidden' || !canvas.hasAttribute('width');
  const waiting = () => {
    for (const canvas of document.querySelectorAll('canvas[data-surface]')) {
      if (!pending(canvas)) continue;
      const box = canvas.getBoundingClientRect();
      if (box.width * box.height > innerWidth * innerHeight / 5 && box.right > 0 && box.left < innerWidth && box.bottom > 0 && box.top < innerHeight) return { canvas, box };
    }
    return null;
  };
  // The picture goes in the same task as the canvas shows: the canvas may be clear where the picture is not.
  const uncover = () => {
    if (!behind) return;
    behind.seen.disconnect();
    for (const name of ['background-image', 'background-size', 'background-position', 'background-repeat']) behind.box.style.removeProperty(name);
    behind = null;
  };
  const cover = (canvas, { width, height }) => {
    if (behind?.canvas === canvas) return true;
    uncover();
    const slug = /\/demo\/([\w-]+)$/.exec(location.pathname)?.[1], shape = width / height, frames = FRAMES[slug] ?? [];
    const which = SHAPES.findIndex((its, i) => frames[i] && Math.abs(shape / its - 1) < (i ? 0.1 : 0.02));
    if (which < 0) return false;
    const seen = new MutationObserver(() => { if (!pending(canvas)) uncover(); });
    seen.observe(canvas, { attributes: true, attributeFilter: ['style', 'width'] });
    behind = { canvas, box: canvas.parentElement, seen };
    // The host gives a canvas an element of its own, a stacking context: nothing else is drawn in it.
    Object.assign(behind.box.style, { backgroundImage: `url("${base}${slug}${which ? '.phone' : ''}-${frames[which]}.webp")`, backgroundSize: '100% auto', backgroundPosition: 'center', backgroundRepeat: 'no-repeat' });
    return true;
  };
  const show = (box) => {
    if (!ring) {
      ring = document.createElement('div');
      ring.setAttribute('role', 'status');
      ring.setAttribute('aria-label', 'Loading');
      // Drawn as the difference with what is behind it: it reads on a white demo and on a black one.
      ring.style.cssText = 'position:fixed;width:26px;height:26px;margin:-13px 0 0 -13px;box-sizing:border-box;border-radius:50%;border:2.5px solid #333;border-top-color:#999;mix-blend-mode:difference;pointer-events:none;z-index:2147483000';
      document.body.append(ring);
      ring.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 200, easing: 'ease-out' });
      const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
      ring.animate(still ? [{ borderColor: '#333' }, { borderColor: '#999' }] : [{ rotate: '0deg' }, { rotate: '360deg' }],
        { duration: still ? 1200 : 800, iterations: Infinity, direction: still ? 'alternate' : 'normal' });
    }
    ring.style.left = `${box.left + box.width / 2}px`;
    ring.style.top = `${box.top + box.height / 2}px`;
  };
  const hide = () => { uncover(); ring?.remove(); ring = null; since = 0; };
  const look = () => {
    timer = 0;
    const now = performance.now(), found = waiting();
    if (!found) hide();
    else {
      since ||= now;
      if (now - since > GIVE_UP) return hide();
      const pictured = now - since >= PICTURE && cover(found.canvas, found.box);
      if (now - since >= (pictured ? AFTER_PICTURE : AFTER)) show(found.box);
      until = now + QUIET;
    }
    if (now < until) timer = setTimeout(look, LOOK);
  };
  const watch = () => { until = performance.now() + QUIET; if (!timer) timer = setTimeout(look, LOOK); };
  for (const cause of ['pointerup', 'keyup', 'popstate', 'pageshow']) addEventListener(cause, watch, { capture: true, passive: true });
})();
