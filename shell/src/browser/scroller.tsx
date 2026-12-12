// Ported 1:1 from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/scroller.tsx. Part of wubble, GPL-3.0-only. wubble's pages in tabs scroll in it, as the design's
// wubble:// pages do in its web view. Its rules are in scroller.css (the design's browser.css scroll-css).
/**
 * Scroll view with Wubble physics: wheel and keys move a target that the content follows on a
 * near-critical spring, touch drags follow 1:1 and fling, and both ends rubber-band (k 34 → the
 * content stretches past the edge and springs back once input stops). An overlay thumb shows while
 * moving and can be dragged.
 */
import { createContext, type ComponentChildren } from 'preact';
import { useEffect, useMemo, useRef } from 'preact/hooks';
import { Loop, Velocity, band, clamp, spring, step } from '../core/physics';
import './scroller.css';

// @source scroll
const SCROLL = {
  follow: [520, 46],   // wheel/keys: ζ ≈ 1, no overshoot inside the page
  release: [420, 38],
  glide: [170, 26],    // to(): a programmatic jump (a settings section), ζ = 1, so long trips read as a move, not a cut  // back from overscroll: ζ ≈ 0.93, home in ~350 ms
  bandK: 34,           // rubber band past the ends
  idleMs: 90,          // wheel quiet for this long → clamp the target
  outBudgetMs: 160,    // past an end, outward wheel input counts only this long; after that it's trackpad
                       // momentum (macOS keeps sending it for seconds) and is ignored, so the page comes home at once
  newGestureMs: 260,   // a wheel gap this long starts a new gesture (and a new budget)
  flingDecay: 3.2,     // touch fling: v *= e^(−3.2 t)
  thumbFade: 900,
} as const;

/**
 * What a page inside a Scroller can ask of it: glide to a y, read where it is, and hear every frame's
 * scroll position (the shown one, rubber band included). Sticky things pin themselves with it, since the
 * content moves by transform and CSS `position: sticky` can't see that.
 */
export interface ScrollApi { to(y: number): void; y(): number; max(): number; on(f: (y: number) => void): () => void }
export const ScrollCtx = createContext<ScrollApi | null>(null);

export function Scroller({ children, active = true, resetKey, onScroll }: { children: ComponentChildren; active?: boolean; resetKey?: unknown; onScroll?: (y: number) => void }) {
  const box = useRef<HTMLDivElement>(null), inner = useRef<HTMLDivElement>(null), thumb = useRef<HTMLDivElement>(null);
  const st = useRef({ pos: spring(0), target: 0, max: 0, h: 0, ch: 0, lastWheel: 0, outAt: 0, outDir: 0, fling: 0, dragging: false, thumbDrag: null as null | { y0: number; t0: number }, shownAt: 0, vel: new Velocity(), touchY: 0, held: false, glide: false });
  const subs = useRef(new Set<(y: number) => void>());
  const loop = useRef<Loop>();

  useEffect(() => {
    const s = st.current, el = box.current!, inn = inner.current!, th = thumb.current!;
    const measure = () => {
      s.h = el.clientHeight; s.ch = inn.scrollHeight; s.max = Math.max(0, s.ch - s.h);
      loop.current!.kick();
    };
    const render = () => {
      const y = s.pos.x;
      const shown = y < 0 ? band(y, SCROLL.bandK * 3) : y > s.max ? s.max + band(y - s.max, SCROLL.bandK * 3) : y;
      inn.style.transform = `translate3d(0, ${(-shown).toFixed(2)}px, 0)`;
      onScroll?.(shown);
      subs.current.forEach(f => f(shown));
      // thumb: proportional, squashes at the ends like the content
      if (s.max > 0) {
        const ratio = s.h / s.ch, tH = Math.max(36, s.h * ratio);
        const over = y < 0 ? -band(y, 40) : y > s.max ? band(y - s.max, 40) : 0;
        const tY = (clamp(y, 0, s.max) / s.max) * (s.h - tH - 8) + 4;
        const sq = Math.max(16, tH - Math.abs(over));
        const top = y < 0 ? 4 : y > s.max ? tY + (tH - sq) : tY;
        th.style.transform = `translate3d(0, ${top.toFixed(2)}px, 0)`;
        th.style.height = sq.toFixed(1) + 'px';
        const vis = s.thumbDrag || s.held || performance.now() - s.shownAt < SCROLL.thumbFade;
        th.classList.toggle('wb-thumb-on', !!vis);
      }
    };
    loop.current = new Loop((dt) => {
      const now = performance.now();
      if (!s.held && !s.thumbDrag) {
        if (Math.abs(s.fling) > 5) { s.target += s.fling * dt; s.fling *= Math.exp(-SCROLL.flingDecay * dt); }
        else s.fling = 0;
        // past an end and no fresh input: the target comes home
        // (a touch fling may carry past an end first; it's stopped 60 px out, below)
        if (now - s.lastWheel > SCROLL.idleMs && !s.fling) s.target = clamp(s.target, 0, s.max);
        const out = s.pos.x < 0 || s.pos.x > s.max;
        const [k, c] = out && now - s.lastWheel > SCROLL.idleMs ? SCROLL.release : s.glide ? SCROLL.glide : SCROLL.follow;
        step(s.pos, s.target, k, c, dt);
        if (s.glide && s.pos.x === s.target) s.glide = false;
        if (s.fling && (s.target < -60 || s.target > s.max + 60)) s.fling = 0;
      }
      render();
      return s.held || !!s.thumbDrag || s.pos.v !== 0 || s.pos.x !== s.target || Math.abs(s.fling) > 5 || now - s.shownAt < SCROLL.thumbFade + 200;
    });
    const ro = new ResizeObserver(measure);
    ro.observe(el); ro.observe(inn);
    measure();

    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey) return;
      e.preventDefault();
      const d = e.deltaMode === 1 ? e.deltaY * 32 : e.deltaMode === 2 ? e.deltaY * s.h : e.deltaY;
      const now = performance.now();
      // a wheel gap or a reversal starts a new gesture
      if (now - s.lastWheel > SCROLL.newGestureMs || (s.outAt && Math.sign(d) !== s.outDir)) s.outAt = 0;
      // past an end, input itself meets resistance
      const out = s.target < 0 ? -s.target : s.target > s.max ? s.target - s.max : 0;
      const outward = out > 0 && Math.sign(d) === Math.sign(s.target - s.max / 2);
      if (outward && !s.outAt) { s.outAt = now; s.outDir = Math.sign(d); }
      // the same gesture still pushing toward an end it has already hit, past the budget: that's
      // momentum. Drop it, and don't let it count as input, so the release spring runs now.
      if (s.outAt && Math.sign(d) === s.outDir && now - s.outAt > SCROLL.outBudgetMs) { s.shownAt = now; s.lastWheel = now - SCROLL.idleMs - 1; loop.current!.kick(); return; }
      s.glide = false;
      s.target += d * (outward ? 1 / (1 + out / 40) : 1);
      s.target = clamp(s.target, -140, s.max + 140);
      s.fling = 0;
      s.lastWheel = s.shownAt = now;
      loop.current!.kick();
    };
    const key = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).closest('input, textarea, [role=slider], [contenteditable]')) return;
      // Space activates a focused button; controls that consume a key stop it themselves
      if (e.key === ' ' && (e.target as HTMLElement).closest('button')) return;
      const page = s.h * 0.88;
      const m: Record<string, number> = { ArrowDown: 64, ArrowUp: -64, PageDown: page, PageUp: -page, ' ': e.shiftKey ? -page : page, Home: -1e9, End: 1e9 };
      if (!(e.key in m)) return;
      e.preventDefault();
      s.glide = false;
      s.target = clamp(s.target + m[e.key], 0, s.max);
      s.shownAt = s.lastWheel = performance.now();
      loop.current!.kick();
    };
    // touch and pen drag the page directly; mouse keeps text selection
    const down = (e: PointerEvent) => {
      if (e.pointerType === 'mouse' || (e.target as HTMLElement).closest('button, input, a, [role=slider], [data-no-scroll]')) return;
      s.held = true; s.glide = false; s.touchY = e.clientY; s.vel.reset(); s.vel.push(0, e.clientY); s.fling = 0;
      s.target = s.pos.x; s.pos.v = 0;
      el.setPointerCapture(e.pointerId);
      loop.current!.kick();
    };
    const move = (e: PointerEvent) => {
      if (!s.held) return;
      const dy = s.touchY - e.clientY; s.touchY = e.clientY;
      const out = s.pos.x < 0 || s.pos.x > s.max;
      s.pos.x += out ? dy * 0.5 : dy; // 1:1 inside, resisted past the ends
      s.target = s.pos.x; s.vel.push(0, e.clientY); s.shownAt = performance.now();
    };
    const up = () => {
      if (!s.held) return;
      s.held = false; s.fling = -s.vel.get().y; s.lastWheel = 0;
      loop.current!.kick();
    };
    el.addEventListener('wheel', wheel, { passive: false });
    el.addEventListener('keydown', key);
    el.addEventListener('pointerdown', down);
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
    el.addEventListener('pointercancel', up);

    // the thumb drags 1:1 along the track
    const tDown = (e: PointerEvent) => { e.stopPropagation(); th.setPointerCapture(e.pointerId); s.thumbDrag = { y0: e.clientY, t0: s.pos.x }; loop.current!.kick(); };
    const tMove = (e: PointerEvent) => {
      if (!s.thumbDrag) return;
      const tH = Math.max(36, s.h * (s.h / s.ch)), k = s.max / Math.max(1, s.h - tH - 8);
      s.pos.x = s.target = clamp(s.thumbDrag.t0 + (e.clientY - s.thumbDrag.y0) * k, 0, s.max); s.pos.v = 0;
    };
    const tUp = () => { s.thumbDrag = null; s.shownAt = performance.now(); };
    th.addEventListener('pointerdown', tDown);
    th.addEventListener('pointermove', tMove);
    th.addEventListener('pointerup', tUp);
    th.addEventListener('pointercancel', tUp);
    return () => {
      loop.current!.stop(); ro.disconnect();
      el.removeEventListener('wheel', wheel); el.removeEventListener('keydown', key);
      el.removeEventListener('pointerdown', down); el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up); el.removeEventListener('pointercancel', up);
      th.removeEventListener('pointerdown', tDown); th.removeEventListener('pointermove', tMove);
      th.removeEventListener('pointerup', tUp); th.removeEventListener('pointercancel', tUp);
    };
  }, []);

  // a new page starts at the top
  useEffect(() => { const s = st.current; s.pos.x = s.pos.v = s.target = s.fling = 0; loop.current?.kick(); }, [resetKey]);
  useEffect(() => { if (active) loop.current?.kick(); }, [active]);

  const api = useMemo<ScrollApi>(() => ({
    to(y) { const s = st.current; s.target = clamp(y, 0, s.max); s.glide = true; s.fling = 0; s.shownAt = performance.now(); loop.current?.kick(); },
    y: () => st.current.pos.x,
    max: () => st.current.max,
    on(f) { subs.current.add(f); return () => { subs.current.delete(f); }; },
  }), []);

  return <div class="wb-scroll" ref={box} tabIndex={-1}>
    <div class="wb-scroll-in" ref={inner}><ScrollCtx.Provider value={api}>{children}</ScrollCtx.Provider></div>
    <div class="wb-thumb" ref={thumb} aria-hidden="true" />
  </div>;
}
