// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/pages/touch-kit.tsx (Active, RM, useLoop, spr, stretchOf, squashAt, Swap, Segmented) and
// src/wubble/pages/touch.tsx (Toggle, pageVars, MENU): the pieces wubble's settings page and the Spaces popup
// (browser/spaces-menu.tsx) are made of. Part of wubble, GPL-3.0-only.
//
// Changed: Calmer motion is the store's (core/physics.ts appearance, which the page writes as it hears it); the
// segments' icons are the browser's stroke family (browser/icons.tsx). Left out with the specimens that use them: the
// specimen stage, the Space switcher, the slider, pin, download, dock, menu trigger and checkboxes.
/**
 * Touch kit: a loop hook that stops with the tab, a reduced-motion-aware spring step, the Overlap swap, the segmented
 * control and the toggle. Everything here is plain springs and DOM writes.
 */
import { createContext, type ComponentChildren } from 'preact';
import { useContext, useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { K, Loop, Stretch, Velocity, appearance, bandClamp, clamp, reducedMotion, spring, squashOf, step, type Spring } from '../core/physics';
import { PHI, motion, popover, size, space, spaces } from '../core/tokens';
import { Icon } from '../browser/icons';
import './touch.css';

/* ───────────────────────────── loop + springs ───────────────────────────── */

/** true while the page's tab is visible. Every loop on the page stops when it turns false. */
export const Active = createContext(true);

/** Reduced motion, kept live: springs snap, stretch stays at 1, wobble keyframes are cut by wubble.css. */
export const RM = { on: reducedMotion() || appearance.calm };
if (typeof matchMedia !== 'undefined') matchMedia('(prefers-reduced-motion: reduce)').addEventListener?.('change', e => { RM.on = e.matches || appearance.calm; });

// @source touch-loop
/**
 * A `Loop` (core/physics.ts) owned by a component. `frame(dt)` returns true while anything still moves;
 * `kick()` wakes it. It stops when the tab goes inactive and wakes again when it comes back.
 */
export function useLoop(frame: (dt: number) => boolean) {
  const active = useContext(Active);
  const fn = useRef(frame); fn.current = frame;
  const on = useRef(active); on.current = active;
  const loop = useRef<Loop | null>(null);
  if (!loop.current) loop.current = new Loop(dt => on.current && fn.current(dt));
  useEffect(() => { if (active) loop.current!.kick(); else loop.current!.stop(); }, [active]);
  useEffect(() => () => loop.current!.stop(), []);
  return loop.current.kick;
}

/** One spring step with a [k, c] preset. Under reduced motion it lands immediately. */
export function spr(s: Spring, target: number, kc: readonly [number, number], dt: number) {
  if (RM.on) { s.x = target; s.v = 0; return false; }
  return step(s, target, kc[0], kc[1], dt);
}

/** Stretch that respects reduced motion: returns the along-travel scale (1 when reduced). */
export function stretchOf(st: Stretch, value: number, dt: number, moving: { v: boolean }) {
  if (RM.on) return 1;
  if (st.update(value, dt)) moving.v = true;
  return st.x;
}

/**
 * The squash token as a function of time, so its strength can scale with impact speed.
 * 1.20×0.84 → 0.95×1.05 → 1.015×0.99 over 500 ms (README › Motion tokens › Squash).
 */
// @source touch-squash
export const SQUASH = { ms: 500, keys: [[0, 1, 1], [0.28, 1.2, 0.84], [0.58, 0.95, 1.05], [0.8, 1.015, 0.99], [1, 1, 1]] as const };
export function squashAt(t: number, amp = 1): [number, number] {
  if (RM.on || t >= 1 || t < 0) return [1, 1];
  const k = SQUASH.keys;
  let i = 0; while (i < k.length - 2 && t > k[i + 1][0]) i++;
  const a = k[i], b = k[i + 1];
  const u = (t - a[0]) / (b[0] - a[0]), e = 1 - (1 - u) * (1 - u); // ease-out between keys
  const sx = a[1] + (b[1] - a[1]) * e, sy = a[2] + (b[2] - a[2]) * e;
  return [1 + (sx - 1) * amp, 1 + (sy - 1) * amp];
}

/* ───────────────────────────── Overlap swap ───────────────────────────── */

// @source touch-swap
/**
 * Overlap crossfade (README › Overlap: in 240 ms, out 190 ms, blur 4 px, shift 7 px).
 * When `k` changes the old content keeps the grid cell and leaves while the new one arrives.
 * CSS transitions (not keyframes), so flipping back mid-way retargets from where it is.
 */
type SwapItem = { k: string; node: ComponentChildren; s: 'pre' | 'in' | 'out' };
export function Swap({ k, children, dir = 'y', class: cls = '' }: { k: string | number; children: ComponentChildren; dir?: 'y' | 'x' | 'up' | 'down'; class?: string }) {
  const key = String(k);
  const list = useRef<SwapItem[]>([{ k: key, node: children, s: 'in' }]);
  const box = useRef<HTMLSpanElement>(null);
  const [, force] = useState(0);
  let cur = list.current.find(i => i.k === key);
  if (!cur || cur.s === 'out') {
    list.current.forEach(i => { if (i !== cur) i.s = 'out'; });
    if (cur) cur.s = 'in';
    else { cur = { k: key, node: children, s: 'pre' }; list.current.push(cur); }
  }
  cur.node = children;
  useLayoutEffect(() => {
    if (!list.current.some(i => i.s === 'pre')) return;
    void box.current?.offsetWidth; // flush the 'pre' styles so the transition runs
    list.current.forEach(i => { if (i.s === 'pre') i.s = 'in'; });
    force(n => n + 1);
  });
  useEffect(() => {
    if (!list.current.some(i => i.s === 'out')) return;
    const t = setTimeout(() => { list.current = list.current.filter(i => i.s !== 'out'); force(n => n + 1); }, 400);
    return () => clearTimeout(t);
  });
  return <span ref={box} class={`tp-sw tp-sw-${dir} ${cls}`}>
    {list.current.map(i => <span key={i.k} class="tp-sw-i" data-s={i.s} aria-hidden={i.s === 'out' ? true : undefined}>{i.node}</span>)}
  </span>;
}

/* ───────────────────────────── Space switcher ───────────────────────────── */

// @source touch-space
/**
 * Segmented control with a liquid indicator.
 * - The indicator follows on the follow spring and stretches along its travel, origin at the trailing
 *   side, so the leading edge reaches for the target and the tail catches up.
 * - Grab it and it follows 1:1, rubber-banding past both ends; release picks the nearest segment,
 *   projected along the fling.
 * - Labels change colour exactly where the indicator covers them: a second, dark label layer is
 *   masked to the indicator's rectangle every frame (a mask, not a colour tween).
 * - Pressing presses the indicator (0.97), because physics owns the labels' neighbour.
 */
export const SEG = {
  follow: K.follow,      // k300 c15: one visible overshoot
  size: K.stretch,       // width settles stiffer than position so the body leads
  band: 26,              // rubber band past both ends while dragged
  wall: 6,               // px: how far a released overshoot may press past an end
  stretchMax: 0.35,      // +35% at 1500 px/s
  press: 0.97,
  pressSpring: [700, 30] as const,
  fling: 0.1,            // s of velocity projected when choosing a segment on release
  radius: 10,
};
export interface SegItem { id: string; label: string; icon?: string; accent?: string }
export function Segmented({ items, value, onChange, label, class: cls = '' }: { items: SegItem[]; value: string; onChange: (id: string) => void; label: string; class?: string }) {
  const row = useRef<HTMLDivElement>(null), ind = useRef<HTMLSpanElement>(null), top = useRef<HTMLDivElement>(null);
  const s = useRef({ x: spring(0), w: spring(0), st: new Stretch(), pr: spring(1), tx: 0, tw: 0, h: 0, held: false, drag: false, raw: 0, off: 0, x0: 0, vel: [] as { t: number; x: number }[], min: 0, max: 0, ready: false }).current;
  const idx = Math.max(0, items.findIndex(i => i.id === value));
  const measure = () => {
    const el = row.current; if (!el) return;
    const b = el.querySelectorAll<HTMLElement>(':scope > button');
    const cur = b[idx]; if (!cur) return;
    s.tx = cur.offsetLeft; s.tw = cur.offsetWidth; s.h = cur.offsetHeight;
    s.min = b[0].offsetLeft; s.max = b[b.length - 1].offsetLeft + b[b.length - 1].offsetWidth;
    if (!s.ready) { s.x.x = s.tx; s.w.x = s.tw; s.ready = true; }
  };
  const paint = (sx: number) => {
    const w = s.w.x, h = s.h;
    // the follow spring's overshoot at an end segment presses into the wall instead of leaving the track
    const x = s.drag ? s.x.x : bandClamp(s.x.x, s.min, s.max - w, SEG.wall);
    const o = s.st.dir > 0 ? 0 : w; // trailing side
    // the leading edge may reach, but never out of the track (unless the body itself is banded out)
    const room = s.st.dir > 0 ? (s.max - x) / w : (x + w - s.min) / w;
    sx = Math.min(sx, Math.max(1, room));
    const sy = squashOf(sx) * s.pr.x, ax = sx * s.pr.x;
    if (ind.current) {
      ind.current.style.width = `${w}px`;
      ind.current.style.transformOrigin = `${o}px 50%`;
      ind.current.style.transform = `translateX(${x}px) scale(${ax},${sy})`;
    }
    if (top.current) {
      const l = x + o - o * ax, r = x + o + (w - o) * ax, t = (h - h * sy) / 2;
      const W = top.current.offsetWidth;
      top.current.style.clipPath = `inset(${t}px ${W - r}px ${t}px ${l}px round ${SEG.radius * Math.min(ax, sy)}px)`;
    }
  };
  const kick = useLoop(dt => {
    const m = { v: false };
    if (s.held && s.drag) { s.x.x = bandClamp(s.raw - s.off, s.min, s.max - s.w.x, SEG.band); s.x.v = 0; m.v = true; }
    else if (spr(s.x, s.tx, SEG.follow, dt)) m.v = true;
    if (spr(s.w, s.tw, SEG.size, dt)) m.v = true;
    if (spr(s.pr, s.held && s.off >= 0 ? SEG.press : 1, SEG.pressSpring, dt)) m.v = true;
    const sx = stretchOf(s.st, s.x.x, dt, m);
    paint(Math.min(1 + SEG.stretchMax, sx));
    return m.v;
  });
  useLayoutEffect(() => {
    measure(); paint(1);
    const ro = new ResizeObserver(() => { const was = s.ready; measure(); if (was) { s.x.x = s.tx; s.w.x = s.tw; } paint(1); });
    if (row.current) ro.observe(row.current);
    return () => ro.disconnect();
  }, []);
  useLayoutEffect(() => { measure(); kick(); }, [value]);

  const local = (e: PointerEvent) => e.clientX - row.current!.getBoundingClientRect().left;
  const end = (e: PointerEvent) => {
    if (!s.held) return;
    s.held = false;
    if (s.drag) {
      const v = s.vel.length > 1 ? (s.vel[s.vel.length - 1].x - s.vel[0].x) / Math.max(0.016, (s.vel[s.vel.length - 1].t - s.vel[0].t) / 1000) : 0;
      const centre = s.x.x + s.w.x / 2 + v * SEG.fling;
      const b = Array.from(row.current!.querySelectorAll<HTMLElement>(':scope > button'));
      let best = 0, bd = Infinity;
      b.forEach((el, i) => { const d = Math.abs(el.offsetLeft + el.offsetWidth / 2 - centre); if (d < bd) { bd = d; best = i; } });
      s.drag = false;
      if (items[best].id !== value) onChange(items[best].id); else { measure(); }
    } else {
      const b = Array.from(row.current!.querySelectorAll<HTMLElement>(':scope > button'));
      const x = local(e);
      const i = b.findIndex(el => x >= el.offsetLeft && x <= el.offsetLeft + el.offsetWidth);
      if (i >= 0 && items[i].id !== value) onChange(items[i].id);
    }
    kick();
  };
  const accent = items[idx]?.accent;
  return <div class={`tp-seg wb-thin ${cls}`} role="tablist" aria-label={label} ref={row}
    style={accent ? { '--tp-seg-on': accent } : undefined}
    onPointerDown={e => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      const x = local(e);
      s.held = true; s.raw = x; s.x0 = x; s.vel = [{ t: performance.now(), x }];
      // Grab the indicator itself to drag it; pressing elsewhere only selects on release.
      s.drag = false; s.off = x >= s.x.x && x <= s.x.x + s.w.x ? x - s.x.x : -1;
      kick();
    }}
    onPointerMove={e => {
      if (!s.held) return;
      const x = local(e); s.raw = x;
      const t = performance.now(); s.vel.push({ t, x }); while (s.vel.length > 2 && t - s.vel[0].t > 80) s.vel.shift();
      if (!s.drag && s.off >= 0 && Math.abs(x - s.x0) > 3) s.drag = true;
      if (s.drag) kick();
    }}
    onPointerUp={end} onPointerCancel={e => { s.drag = false; end(e); }}
    onKeyDown={e => {
      const d = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0;
      if (!d) return;
      e.preventDefault(); e.stopPropagation();
      const n = clamp(idx + d, 0, items.length - 1);
      onChange(items[n].id);
      requestAnimationFrame(() => row.current?.querySelectorAll<HTMLElement>(':scope > button')[n]?.focus());
    }}>
    <span class="tp-seg-ind" ref={ind} aria-hidden="true" />
    {items.map((it, i) => <button key={it.id} class="tp-seg-btn" role="tab" aria-selected={i === idx} tabIndex={i === idx ? 0 : -1}
      onClick={e => { if (e.detail === 0) onChange(it.id); }}>
      {it.icon && <Icon name={it.icon} />}<span>{it.label}</span>
    </button>)}
    <div class="tp-seg-top" ref={top} aria-hidden="true">
      {items.map(it => <span key={it.id} class="tp-seg-btn">{it.icon && <Icon name={it.icon} />}<span>{it.label}</span></span>)}
    </div>
  </div>;
}

/* ───────────────────────────── Toggle (touch.tsx) ───────────────────────────── */

// @source touch-toggle
/**
 * The knob travels on the follow spring and stretches with speed. It can't overshoot the track: when it
 * reaches the wall its speed becomes a squash against that wall (1.30×0.78 → 0.93×1.07 → 1.03×0.98),
 * scaled by how hard it hit. The accent fill is a mask that blooms out of the knob as it travels.
 * Hold to widen the knob; drag it 1:1 (rubber band past the ends); a fling decides the side.
 */
/** Two sizes: the specimen (92×52) and the settings row (50×30). travel = w − 2·pad − knob. */
/** A toggle `h` high is φ times as wide, its knob `pad` inside: lg 69 × 43, sm 42 × 26. */
const toggle = (h: number, pad: number) => ({ w: Math.floor(h * PHI), h, pad, knob: h - 2 * pad });
export const TOGGLE_SIZE = { lg: toggle(size.rowTall, space[3]), sm: toggle(size.control, space[2]) } as const;
const TOGGLE = {
  follow: K.follow,           // k300 c15
  band: 26,                   // dragging past either end
  hold: [700, 24] as const,   // the held knob widens…
  holdScale: 1.14,            // …by 14%, away from its travel
  landing: 90,                // px/s: hitting the wall faster than this squashes the knob
  fullSquash: 650,            // px/s for the full-strength squash
  fling: 0.12,                // s of drag velocity projected when deciding the side
  slop: 3,                    // px before a press becomes a drag
};
/**
 * Controlled: `on` from outside springs the knob there from wherever it is (a reset, or a click on the
 * row around it), with the same wall squash as a tap.
 */
export function Toggle({ on: prop, onChange, label, size = 'lg' }: { on: boolean; onChange(v: boolean): void; label: string; size?: keyof typeof TOGGLE_SIZE }) {
  const G = TOGGLE_SIZE[size], T = G.w - 2 * G.pad - G.knob;
  const [on, setOn] = useState(prop);
  const btn = useRef<HTMLButtonElement>(null), knob = useRef<HTMLSpanElement>(null), fillEl = useRef<HTMLSpanElement>(null);
  const s = useRef({ on: prop, x: spring(prop ? T : 0), st: new Stretch(), hs: spring(1), held: false, drag: false, x0: 0, p0: 0, raw: 0, vel: new Velocity(), q: { t: 1, amp: 1, side: 1 } }).current;
  const report = useRef(onChange); report.current = onChange;
  const paint = (sx: number) => {
    const x = s.x.x, K2 = G.knob, R = G.h / 2;
    const [qx, qy] = squashAt(s.q.t, s.q.amp);
    const k = sx * s.hs.x;
    const o1 = s.held ? (s.on ? K2 : 0) : (s.st.dir > 0 ? 0 : K2); // held: widen away from travel; moving: trailing side
    const o2 = s.q.side > 0 ? K2 : 0;                               // squash against the wall it hit
    if (knob.current) knob.current.style.transform =
      `translateX(${x}px) translateX(${o1}px) scale(${k},${squashOf(k)}) translateX(${-o1}px) translateX(${o2}px) scale(${qx},${qy}) translateX(${-o2}px)`;
    if (fillEl.current) {
      // the fill is a mask that blooms out of the knob's centre
      const t = clamp(x / T, 0, 1) ** 0.8, c = G.pad + x + K2 / 2;
      const l = c * (1 - t), r = G.w - (c + (G.w - c) * t), v = R * (1 - t);
      fillEl.current.style.clipPath = `inset(${v}px ${r}px ${v}px ${l}px round ${R}px)`;
    }
  };
  const kick = useLoop(dt => {
    const m = { v: false };
    if (s.held && s.drag) { s.x.x = bandClamp(s.p0 + s.raw - s.x0, 0, T, TOGGLE.band); s.x.v = 0; m.v = true; }
    else {
      const tgt = s.on ? T : 0;
      if (spr(s.x, tgt, TOGGLE.follow, dt)) m.v = true;
      const into = s.on ? s.x.x > T && s.x.v > 0 : s.x.x < 0 && s.x.v < 0;
      if (into) { // the wall takes the energy
        const speed = Math.abs(s.x.v);
        s.x.x = tgt; s.x.v = 0;
        if (speed > TOGGLE.landing * T / 40) s.q = { t: 0, amp: clamp(speed / (TOGGLE.fullSquash * T / 40), 0.35, 1), side: s.on ? 1 : -1 };
      }
    }
    if (s.q.t < 1) { s.q.t += (dt * 1000) / 500; m.v = true; }
    if (spr(s.hs, s.held ? TOGGLE.holdScale : 1, TOGGLE.hold, dt)) m.v = true;
    paint(Math.min(1.35, stretchOf(s.st, s.x.x, dt, m)));
    return m.v;
  });
  useLayoutEffect(() => paint(1), []);
  const set = (v: boolean, tell = true) => { const was = s.on; s.on = v; setOn(v); if (tell && v !== was) report.current(v); kick(); };
  useEffect(() => { if (prop !== s.on && !s.held) set(prop, false); }, [prop]);
  const end = () => {
    if (!s.held) return;
    s.held = false;
    if (s.drag) { s.drag = false; set(s.x.x + s.vel.get().x * TOGGLE.fling > T / 2); }
    else set(!s.on);
  };
  return <button ref={btn} class={`tp-tg tp-tg-${size} wb-thin wb-press ${on ? 'on' : ''}`} role="switch" aria-checked={on} aria-label={label}
      style={{ '--tg-w': `${G.w}px`, '--tg-h': `${G.h}px`, '--tg-pad': `${G.pad}px`, '--tg-knob': `${G.knob}px` }}
      onClick={e => { if (e.detail === 0) set(!s.on); }}
      onPointerDown={e => {
        if (e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        s.held = true; s.drag = false; s.x0 = s.raw = e.clientX; s.p0 = s.x.x; s.vel.reset(); s.vel.push(e.clientX, 0); kick();
      }}
      onPointerMove={e => {
        if (!s.held) return;
        s.raw = e.clientX; s.vel.push(e.clientX, 0);
        if (!s.drag && Math.abs(s.raw - s.x0) > TOGGLE.slop) s.drag = true;
      }}
      onPointerUp={end} onPointerCancel={end}>
      <span class="tp-tg-fill" ref={fillEl} />
      <span class="tp-tg-knob" ref={knob} />
    </button>;
}
/* ───────────────────────────── Menu (touch.tsx) ───────────────────────────── */

// @source touch-menu
/**
 * Thick glass. It enters from the trigger: transform origin at the trigger's centre, from scale 0.95
 * and 4 px blur, 220 ms ease-out. Rows arrive 30 ms apart behind the body. The exit is 20% shorter
 * (176 ms) and shrinks back toward the trigger with no stagger. CSS transitions, so reopening mid-exit
 * reverses from where it is. One highlight glides between rows.
 */
export const MENU = {
  in: motion.dropdown.in,       // 220 ms, ease-out
  out: motion.dropdown.out,     // 176 ms, ease-in-out (20% shorter)
  from: motion.dropdown.from,   // scale 0.95
  blur: 4,
  stagger: motion.overlap.stagger, // 30 ms between rows
  first: 40,                    // ms: the first row lands just behind the body
  gap: popover.gap,             // px between trigger and menu
};

/* ───────────────────────────── page (touch.tsx) ───────────────────────────── */

/** CSS variables for the page: the Space accent and its three dyes (stage discs). */
export function pageVars(accent: string) {
  const sp = spaces.find(s => s.accent.toLowerCase() === accent.toLowerCase()) ?? spaces[0];
  return { '--tp-accent': accent, '--tp-dye0': sp.dye[0], '--tp-dye1': sp.dye[1], '--tp-dye2': sp.dye[2] };
}
