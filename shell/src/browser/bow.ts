// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The bowed string as data: one curve, drawn (seam.ts, split.ts) and sampled into an edge table that the edges it
// separates follow: the host's page edge (layout.content {left, right}) and the sidebar's sections. Ported from
// wubble 0.6.6 (tag v0.6.6, crates/wubble-core/src/bow.rs, the owner's own); the curves are the design's (the
// owner's design repo, src/wubble/browser/seam.ts `clip` and split.ts `stringRect`).
import { clamp } from '../core/physics';

/** Which of the design's strings: their control heights differ a little (seam.ts `clip`, split.ts `stringRect`). */
export type Curve = 'seam' | 'split';
/** Below this |bend| (px) a string is straight: no edge bows. */
export const BOWED = 0.05;
/** The table's pitch never goes under this (px): a 70 px bow sampled every 4 px is within 0.1 px of the curve. */
const MIN_STEP = 4;
/** At most this many samples (the host reads no more). */
const MAX_SAMPLES = 256;
/** Each curve's control heights, as shares of the way from the top to the grab and from the grab to the bottom:
 *  [upper at x, upper at x + b, lower at x + b, lower at x]. A new curve is a row. */
const CONTROLS: Record<Curve, [number, number, number, number]> = {
  seam: [0.5, 0.45, 0.55, 0.5],
  split: [0.5, 0.55, 0.45, 0.5],
};

export type Point = [number, number];

/** The edge from (x, top) down to (x, bot), bowed to x + b at height g: two cubics sharing (x + b, g), 7 points. */
export function bowPoints(curve: Curve, x: number, b: number, top: number, g: number, bot: number): Point[] {
  const [u0, u1, l0, l1] = CONTROLS[curve];
  return [
    [x, top], [x, top + (g - top) * u0], [x + b, top + (g - top) * u1], [x + b, g],
    [x + b, g + (bot - g) * l0], [x, g + (bot - g) * l1], [x, bot],
  ];
}

const f = (n: number) => n.toFixed(2);
/** `C… C…` through the points after the first (the current point), formatted as the design's (toFixed(2)). */
export function cubics(p: Point[]) {
  return [1, 4].map(i => `C${f(p[i][0])} ${f(p[i][1])} ${f(p[i + 1][0])} ${f(p[i + 1][1])} ${f(p[i + 2][0])} ${f(p[i + 2][1])}`).join(' ');
}

/** How far a bowed edge is displaced along x, every `step` px down from its top. */
export interface EdgeTable { step: number; offset: number[] }

const bezier = (p: number[], t: number) => {
  const s = 1 - t;
  return s * s * s * p[0] + 3 * s * s * t * p[1] + 3 * s * t * t * p[2] + t * t * t * p[3];
};
/** The x of one cubic (4 points) at height y, by bisection on its height, which rises with t for both curves. */
function xAt(c: Point[], y: number) {
  const ys = c.map(p => p[1]), xs = c.map(p => p[0]);
  let lo = 0, hi = 1;
  for (let i = 0; i < 40; i++) {
    const mid = (lo + hi) / 2;
    if (bezier(ys, mid) < y) lo = mid; else hi = mid;
  }
  return bezier(xs, (lo + hi) / 2);
}

/** `curve` bowed by `bend` at height `gy` between `top` and `bot` (clamped 4 px inside, as the design does), sampled
 *  from 0 to `h`; 0 outside (top, bot). Undefined while straight. */
export function edgeTable(curve: Curve, bend: number, gy: number, top: number, bot: number, h: number): EdgeTable | undefined {
  if (Math.abs(bend) < BOWED || bot - top < 8 || h <= 0) return undefined;
  const step = Math.max(MIN_STEP, Math.ceil(h / (MAX_SAMPLES - 1)));
  const g = clamp(gy, top + 4, bot - 4);
  const p = bowPoints(curve, 0, bend, top, g, bot);
  const offset = Array.from({ length: Math.floor(h / step) + 1 }, (_, i) => {
    const y = i * step;
    const x = y <= top || y >= bot ? 0 : xAt(y < g ? p.slice(0, 4) : p.slice(3), y);
    return Math.round(x * 100) / 100;
  });
  return { step, offset };
}

/** The table's displacement at height `y`, linear between samples, 0 outside. */
export function edgeAt(t: EdgeTable | undefined, y: number) {
  if (!t || t.offset.length < 2) return 0;
  const u = y / t.step;
  if (u < 0 || u > t.offset.length - 1) return 0;
  const i = Math.min(Math.floor(u), t.offset.length - 2), k = u - i;
  return t.offset[i] + (t.offset[i + 1] - t.offset[i]) * k;
}
