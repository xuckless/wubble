// Ported 1:1 from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2, src/wubble/core/physics.ts.
// Added: appearance, the settings the design reads from this device's storage in squeeze.ts and touch-kit.tsx.
/** Wubble physics: framework-free. Springs, rubber bands, loops and velocity. */

// @source physics-constants
/** Rubber-band limits (k, px) per kind of thing being pulled past its end. */
export const BAND_K = { controls: 26, seams: 34, scroll: 34, window: 60 } as const;
/** Loop and spring constants: dt is capped so a stalled tab never explodes a spring; a spring rests under REST. */
export const DT_CAP = 0.032;
export const REST = 0.02;

export interface Spring { x: number; v: number }
export const spring = (x = 0): Spring => ({ x, v: 0 });

/** Rubber band: an overshoot `d` (px) maps onto an asymptote of `k` px. */
// @source rubber-band
export const band = (d: number, k: number) => Math.sign(d) * k * (1 - 1 / (Math.abs(d) / k + 1));

/** Clamp with rubber banding past both ends. */
export const bandClamp = (v: number, min: number, max: number, k: number) =>
  v < min ? min + band(v - min, k) : v > max ? max + band(v - max, k) : v;

export const clamp = (v: number, min: number, max: number) => Math.max(min, Math.min(max, v));
export const lerp = (a: number, b: number, t: number) => a + (b - a) * t;

export const reducedMotion = () =>
  typeof matchMedia !== 'undefined' && matchMedia('(prefers-reduced-motion: reduce)').matches;

/** wubble: Settings › Appearance as this page last heard it from the store, which owns it (wubble-core state.rs
 *  Appearance; the design kept it on the device, read in squeeze.ts calm and touch-kit.tsx calmPref). Each page writes
 *  what it hears here. */
export const appearance = { breathe: false, calm: false };

/** One semi-implicit Euler step of a damped spring. Returns true while still moving. */
// @source spring
export function step(s: Spring, target: number, k: number, c: number, dt: number): boolean {
  const a = -k * (s.x - target) - c * s.v;
  s.v += a * dt;
  s.x += s.v * dt;
  if (Math.abs(s.v) < REST && Math.abs(s.x - target) < REST) { s.x = target; s.v = 0; return false; }
  return true;
}

/** Spring presets from the tokens board: [k, c]. */
// @source spring-presets
export const K = {
  follow: [300, 15],
  stretch: [700, 24],
  window: [380, 30],
  seamHeld: [150, 20],
  seamRelease: [260, 24],
  seamBend: [520, 9],
  contents: [210, 21],
  pop: [520, 16],
} as const satisfies Record<string, readonly [number, number]>;

/**
 * Stretch factor for a moving part: grows with speed up to +35%, springing on its own
 * so it lags and overshoots a little. Pair with `squashOf` for the cross axis.
 */
// @source stretch
export class Stretch {
  s = spring(1);
  vel = 0;
  dir = 1;
  private last = NaN;
  /** Feed the moving value once per frame. Returns true while the stretch is still settling. */
  update(value: number, dt: number, max = 0.35, full = 1500): boolean {
    const inst = Number.isNaN(this.last) ? 0 : (value - this.last) / Math.max(dt, 1e-3);
    this.last = value;
    return this.speed(inst, dt, max, full);
  }
  /** Feed the part's velocity (px/s) instead, where it is known: a part whose position jumps (it is measured off a
   *  moving origin) still stretches only with its own speed. */
  speed(velocity: number, dt: number, max = 0.35, full = 1500): boolean {
    this.vel = this.vel * 0.6 + velocity * 0.4;
    if (Math.abs(this.vel) > 30) this.dir = Math.sign(this.vel);
    return step(this.s, 1 + Math.min(max, Math.abs(this.vel) / full), K.stretch[0], K.stretch[1], dt) || Math.abs(this.vel) > 1;
  }
  get x() { return this.s.x; }
}
/** Lists, menus and dropdowns are 15% calmer than free controls: rows squeeze less and their highlights stretch less. */
// @source list-calm
export const LIST_CALM = 0.85;
/** Cross-axis scale that keeps area constant. */
export const squashOf = (s: number) => 1 / Math.sqrt(s);

/**
 * A rAF loop that only runs while `frame` asks for more. `kick()` wakes it.
 * dt is in seconds and capped at 32 ms. It pauses while the document is hidden.
 */
// @source loop
export class Loop {
  private raf = 0;
  private last = 0;
  constructor(private frame: (dt: number, now: number) => boolean) {}
  kick = () => {
    if (this.raf) return;
    this.last = performance.now();
    this.raf = requestAnimationFrame(this.tick);
  };
  private tick = (now: number) => {
    const dt = Math.min(DT_CAP, (now - this.last) / 1000);
    this.last = now;
    if (document.hidden) { this.raf = 0; document.addEventListener('visibilitychange', this.kick, { once: true }); return; }
    this.raf = this.frame(dt, now) ? requestAnimationFrame(this.tick) : 0;
  };
  get running() { return this.raf !== 0; }
  stop() { cancelAnimationFrame(this.raf); this.raf = 0; document.removeEventListener('visibilitychange', this.kick); }
}

/** Tracks pointer velocity (px/s) over the last ~80 ms, for flings. */
// @source velocity
export class Velocity {
  private pts: { t: number; x: number; y: number }[] = [];
  push(x: number, y: number, t = performance.now()) {
    this.pts.push({ t, x, y });
    while (this.pts.length > 2 && t - this.pts[0].t > 80) this.pts.shift();
  }
  get(): { x: number; y: number } {
    const p = this.pts;
    if (p.length < 2) return { x: 0, y: 0 };
    const a = p[0], b = p[p.length - 1], dt = Math.max(1, b.t - a.t) / 1000;
    return { x: (b.x - a.x) / dt, y: (b.y - a.y) / dt };
  }
  reset() { this.pts = []; }
}

/** CSS easings from the tokens. */
export const EASE = {
  out: 'cubic-bezier(.22,1,.36,1)',
  inOut: 'cubic-bezier(.65,0,.35,1)',
  spring: 'cubic-bezier(.3,1.55,.5,1)',
  in: 'cubic-bezier(.55,0,1,.45)',
};
