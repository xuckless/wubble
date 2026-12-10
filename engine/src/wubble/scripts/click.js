// wubble's click guard, in the page (SPDX-License-Identifier: GPL-3.0-only).
//
// What the pointer went down on, measured as the host saw the press (`page_tools.cc`), so the
// browser can judge the window, navigation or download the click leads to by what the user could
// see (wubble-core `click_guard::Click`); and `unclick`, which removes the invisible overlay the
// last press landed on. Runs as part of one expression the host builds (`page_script.cc`); the
// element pressed is kept on the isolated world's `window` (the page cannot reach it) until the
// next press or `unclick`.
//
// Cut from wubble 0.6.6's cosmetic.js (tag v0.6.6, crates/wubble/assets/cosmetic.js, its clicks
// part: opacityOf, coverOf, paintedOf, positioned, onPress, unseen, unclick), the owner's own: the
// press is the host's point here, not a capture listener's event.
var wubbleClick = (function () {
  'use strict';
  if (window.__wubbleClick) return window.__wubbleClick;
  const doc = document;
  const DRAWN = new Set(['IMG', 'VIDEO', 'CANVAS', 'svg', 'SVG', 'IFRAME', 'EMBED', 'OBJECT',
    'INPUT', 'SELECT', 'TEXTAREA', 'BUTTON', 'PICTURE']);
  const CONTROL = 'a[href],area[href],button,input,select,textarea,label,summary,' +
    '[role="button"],[role="link"]';
  let pressed = null; // the element the last press landed on
  function opacityOf(el) {
    let o = 1;
    for (let e = el, k = 0; e && e.nodeType === 1 && k < 64; e = e.parentElement, k++) {
      const v = parseFloat(getComputedStyle(e).opacity);
      if (!isNaN(v)) o *= v;
    }
    return o;
  }
  function coverOf(el) {
    const r = el.getBoundingClientRect(), w = innerWidth, h = innerHeight;
    if (!w || !h) return 0;
    const x = Math.max(0, Math.min(r.right, w) - Math.max(r.left, 0));
    const y = Math.max(0, Math.min(r.bottom, h) - Math.max(r.top, 0));
    return (x * y) / (w * h);
  }
  function paintedOf(el) {
    // the page itself is drawn (Chromium paints its canvas)
    if (el === doc.body || el === doc.documentElement || DRAWN.has(el.tagName)) return true;
    const st = getComputedStyle(el);
    if (st.backgroundImage && st.backgroundImage !== 'none') return true;
    const bg = /rgba?\(([^)]*)\)/.exec(st.backgroundColor || '');
    if (bg) {
      const p = bg[1].split(/[\s,/]+/).filter(Boolean);
      if (p.length < 4 || parseFloat(p[3]) > 0) return true;
    }
    for (const n of el.childNodes) if (n.nodeType === 3 && n.textContent.trim()) return true;
    return false;
  }
  function positioned(el) {
    const p = getComputedStyle(el).position;
    return p === 'fixed' || p === 'absolute';
  }
  // The element at viewport point (x, y), CSS px, as `click_guard::Click`; null for none.
  function measure(x, y) {
    const el = doc.elementFromPoint(x, y);
    pressed = el;
    if (!el || el.nodeType !== 1) return null;
    const link = el.closest('a[href],area[href]');
    return {
      opacity: opacityOf(el),
      cover: coverOf(el),
      painted: paintedOf(el),
      control: !!el.closest(CONTROL),
      href: link ? link.href : null,
      download: !!link && link.hasAttribute('download'),
    };
  }
  // `click_guard::Click::unseen` with the browser's numbers.
  function unseen(el, rule) {
    return opacityOf(el) < rule.opacity || (coverOf(el) >= rule.cover && !paintedOf(el));
  }
  // The overlay goes, so the next click reaches what the user aimed at: the outermost
  // positioned ancestor as unseen as the element pressed (the overlay, not a piece of it).
  // Only a positioned or transparent one: a page's own layout is never removed.
  function unclick(rule) {
    let el = pressed;
    pressed = null;
    if (!el || !el.isConnected || !unseen(el, rule)) return false;
    for (let up = el.parentElement; up && up !== doc.body && up !== doc.documentElement &&
      positioned(up) && unseen(up, rule); up = up.parentElement) el = up;
    if (el === doc.body || el === doc.documentElement) return false;
    if (!positioned(el) && opacityOf(el) >= rule.opacity) return false;
    el.remove();
    return true;
  }
  return (window.__wubbleClick = { measure: measure, unclick: unclick });
})();
