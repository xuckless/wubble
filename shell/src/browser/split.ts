// Ported 1:1 from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/split.ts. Part of wubble, GPL-3.0-only.
//
// wubble: the panes are pages in the host's MIDDLE layer, above BOTTOM where this runs, so a pane's box goes to the
// host (chrome.tsx, layout.content {panes}) with its bowed edges as tables (paneEdges, bow.ts: the host masks the
// page along them while a string bows). The curves are bow.ts's (one owner with the tables, as wubble 0.6.6). The
// geometry and springs are the design's, unchanged.
/**
 * Split view: up to three pages side by side, divided by the same rubber strings as the sidebar.
 * Framework-free like `seam.ts`: feed it pointers, step it, read pane rects and edge paths.
 *
 * Every divider behaves like the sidebar's seam:
 * - held: it follows the pointer on the held spring (150/20), rubber-bands (k 34) past a pane's
 *   minimum, and the string bows toward the pointer at the grab height (saturating at 70 px);
 * - pulled further, past the close point, the pane gives way: it shrinks toward nothing on the
 *   band, showing that letting go will close it (as the sidebar shows the rail before you let go);
 * - released: the release spring (260/24) settles it and the bow twangs out on the bend spring
 *   (520/9, ζ ≈ 0.2), the same follow-through as the sidebar.
 *
 * Geometry: seam j sits at the centre of the gap between pane j and pane j+1 (`c[j]`, px from the
 * web view's left). Pane j spans [c[j−1] + gap/2, c[j] − gap/2], with c[−1] = −gap/2 and
 * c[n−1] = width + gap/2, so outer panes reach the edges. Closing pane k moves one of its seams onto
 * the other: when they meet, the layout is exactly the layout without that pane, so it's removed
 * with no jump.
 */
import { K, band, bandClamp, clamp, spring, step, type Spring } from '../core/physics';
import { chrome } from '../core/tokens';
import { bowPoints, cubics, edgeTable, type Curve } from './bow';

// @source split
export const SPLIT = {
  maxPanes: 3,
  gap: chrome.inset,     // 8: the window's glass shows between pages, like round the web view
  minPane: 280,          // narrowest a page settles at
  bandK: 34,             // rubber band past the minimum (the sidebar seam's k)
  bendK: 70,             // the string's bow saturates at 70 px
  toClose: 140,          // held narrower than this, the pane gives way; released there, it closes
  margin: 72,            // pane boxes extend this far each side so a bow can bulge outward
  held: K.seamHeld, release: K.seamRelease, bendSpring: K.seamBend,
  keyStep: 24, keyKick: 220,
} as const;

/** A bowed vertical edge: how far it bows, where along it the bow peaks, and whose curve (the split's unless said). */
export interface Bow { bend: number; gy: number; curve?: Curve }

const f = (n: number) => n.toFixed(2);
/** Edge from (x, top) down to (x, bot), bowed to x + b at height g (bow.ts). Two cubics, straight when b = 0. */
const curvesDown = (x: number, b: Bow, top: number, g: number, bot: number) => cubics(bowPoints(b.curve ?? 'split', x, b.bend, top, g, bot));
const edgeDown = (x: number, b: Bow, top: number, g: number, bot: number) => `L${f(x)} ${f(top)} ` + curvesDown(x, b, top, g, bot);
/** The same edge traversed bottom to top. */
const edgeUp = (x: number, b: Bow, bot: number, g: number, top: number) =>
  `L${f(x)} ${f(bot)} ` + cubics(bowPoints(b.curve ?? 'split', x, b.bend, top, g, bot).reverse());

// @source string-rect
/**
 * A rounded rect from x0 to x1 (height h, corner radius r) whose left and/or right edge is a bowed
 * string. Used for the web view (sidebar string on the left, Source string on the right), each split
 * pane, and the Source panel. Positive bend bows right.
 */
export function stringRect(x0: number, x1: number, h: number, r: number, L?: Bow, R?: Bow) {
  const top = r, bot = h - r;
  const g = (b?: Bow) => clamp(b?.gy ?? h / 2, top + 4, bot - 4);
  const rr = Math.max(0, Math.min(r, (x1 - x0) / 2));
  return `M${f(x0 + rr)} 0 L${f(x1 - rr)} 0 Q${f(x1)} 0 ${f(x1)} ${f(top)} ` +
    (R && Math.abs(R.bend) > 0.01 ? edgeDown(x1, R, top, g(R), bot) : `L${f(x1)} ${f(bot)}`) +
    ` Q${f(x1)} ${f(h)} ${f(x1 - rr)} ${f(h)} L${f(x0 + rr)} ${f(h)} Q${f(x0)} ${f(h)} ${f(x0)} ${f(bot)} ` +
    (L && Math.abs(L.bend) > 0.01 ? edgeUp(x0, L, bot, g(L), top) : `L${f(x0)} ${f(top)}`) +
    ` Q${f(x0)} 0 ${f(x0 + rr)} 0 Z`;
}

/** Just the bowed line (for drawing a held string). */
export function stringLine(x: number, h: number, r: number, b: Bow) {
  const top = r, bot = h - r, g = clamp(b.gy, top + 4, bot - 4);
  return `M${f(x)} ${f(top)} ` + curvesDown(x, b, top, g, bot);
}

/** The edge tables of a pane's bowed sides (bow.ts), for the host's page; none while straight. */
export function paneEdges(h: number, r: number, L?: Bow, R?: Bow) {
  const table = (b?: Bow) => b && edgeTable(b.curve ?? 'split', b.bend, b.gy, r, h - r, h);
  return { left: table(L), right: table(R) };
}

export interface PaneRect { id: number; x0: number; x1: number; L?: Bow; R?: Bow }

export class Split {
  ids: number[] = [];
  /** seam centres, px from the web view's left */
  c: Spring[] = [];
  bend: Spring[] = [];
  gy: number[] = [];
  /** where each seam rests, as a fraction of the width */
  stops: number[] = [];
  width = 0;
  h = 0;
  held = -1;
  px = 0; py = 0;
  /** pane closing: the pane index and the seam carrying it shut */
  closing: null | { k: number; s: number } = null;
  /** panes a drag never closes: the one page an extension panel sits beside (the pane to close is the panel) */
  keep = new Set<number>();
  /** called once a closing pane has fully gone; the owner removes it from the model */
  onClosed?: (id: number, stops: number[]) => void;
  /** called when a release settles new stops; the owner stores them */
  onStops?: (stops: number[]) => void;

  private fresh = true;
  get n() { return this.ids.length; }
  /** Forget the layout (switching Space): the next sync places panes at their stops, no animation. */
  reset() { this.ids = []; this.c = []; this.bend = []; this.gy = []; this.closing = null; this.held = -1; this.fresh = true; }
  private left(j: number) { return j < 0 ? -SPLIT.gap / 2 : this.c[j].x; }
  private right(j: number) { return j >= this.n - 1 ? this.width + SPLIT.gap / 2 : this.c[j].x; }

  /**
   * Adopt the model's panes. A new pane enters with no width where it will appear (beside the page it
   * joins), and the seams around it spring open; existing seams keep their springs.
   */
  sync(ids: number[], stops: number[]) {
    if (this.closing) return; // the closing animation owns the layout until it hands back
    const same = ids.length === this.ids.length && ids.every((id, i) => id === this.ids[i]);
    if (!same) {
      const c: Spring[] = [], bend: Spring[] = [], gy: number[] = [];
      const end = this.width && !this.fresh ? this.width + SPLIT.gap / 2 : NaN; // NaN: width unknown yet, place at the stop
      const oldN = this.n, oldC = this.c;
      const rightOf = (o: number) => o < oldN - 1 ? oldC[o].x : end;
      const leftOf = (o: number) => o > 0 ? oldC[o - 1].x : -SPLIT.gap / 2;
      for (let j = 0; j < ids.length - 1; j++) {
        // a seam that already separated these two panes keeps its spring
        const old = this.ids.indexOf(ids[j]), oldNext = this.ids.indexOf(ids[j + 1]);
        const keep = old >= 0 && old < oldC.length && this.ids[old + 1] === ids[j + 1];
        // a new seam starts where the pane it opens has no width yet
        const start = old >= 0 ? rightOf(old) : oldNext >= 0 ? leftOf(oldNext) : end;
        c.push(keep ? this.c[old] : spring(oldN ? start : end));
        bend.push(keep ? this.bend[old] : spring());
        gy.push(keep ? this.gy[old] : this.h / 2);
        if (!keep && !this.fresh) bend[j].v = -260; // opening twangs the new string toward the page it makes room for
      }
      this.ids = ids.slice(); this.c = c; this.bend = bend; this.gy = gy;
    }
    this.stops = stops.slice();
    this.fresh = false;
  }

  /** Close pane k the same way a drag does: its seam carries it shut, then onClosed fires. */
  close(id: number) {
    const k = this.ids.indexOf(id);
    if (k < 0 || this.n < 2) return;
    const s = k < this.n - 1 ? k : k - 1;
    this.closing = { k, s };
    this.bend[s].v += (s === k ? -1 : 1) * 260;
  }

  // @source split-drag
  grab(j: number, px: number, py: number) {
    this.held = j; this.px = px; this.py = py;
    this.gy[j] = clamp(py, 18, this.h - 18);
  }
  drag(px: number, py: number) { this.px = px; this.py = py; }
  release() {
    const j = this.held;
    if (j < 0) return;
    this.held = -1;
    const lo = this.left(j - 1), hi = this.right(j + 1);
    const wl = this.px - lo - SPLIT.gap, wr = hi - this.px - SPLIT.gap;
    if (wl < SPLIT.toClose && !this.keep.has(this.ids[j])) { this.closing = { k: j, s: j }; return; }
    if (wr < SPLIT.toClose && !this.keep.has(this.ids[j + 1])) { this.closing = { k: j + 1, s: j }; return; }
    this.stops[j] = clamp(this.c[j].x, lo + SPLIT.gap + SPLIT.minPane, hi - SPLIT.gap - SPLIT.minPane) / this.width;
    this.onStops?.(this.stops.slice());
  }
  /** Keyboard: move a seam a step, with a twang. */
  nudge(j: number, dir: number) {
    const lo = this.left(j - 1), hi = this.right(j + 1);
    this.stops[j] = clamp(this.stops[j] * this.width + dir * SPLIT.keyStep, lo + SPLIT.gap + SPLIT.minPane, hi - SPLIT.gap - SPLIT.minPane) / this.width;
    this.bend[j].v += dir * SPLIT.keyKick; this.gy[j] = this.h / 2;
    this.onStops?.(this.stops.slice());
  }
  /** Even shares (double-click a seam). */
  even() {
    this.stops = this.c.map((_, j) => (j + 1) / this.n);
    this.c.forEach((_, j) => { this.bend[j].v += 160 * (j % 2 ? -1 : 1); });
    this.onStops?.(this.stops.slice());
  }

  /** `width`, `h`: the web view's size. Returns true while anything moves. */
  step(dt: number, width: number, h: number) {
    if (this.width && width !== this.width && this.n) {
      // the web view resized (sidebar, Source, window): seams keep their share, no spring lag
      const k = width / this.width;
      this.c.forEach(c => { c.x *= k; });
    }
    this.width = width; this.h = h;
    // place unplaced seams first: a seam reads its neighbours' positions, so none may still be NaN
    this.c.forEach((c, j) => { if (Number.isNaN(c.x)) c.x = this.stops[j] * width; });
    let moving = false;
    for (let j = 0; j < this.n - 1; j++) {
      const c = this.c[j], b = this.bend[j];
      const lo = this.left(j - 1), hi = this.right(j + 1);
      const minL = lo + SPLIT.gap + SPLIT.minPane, maxR = hi - SPLIT.gap - SPLIT.minPane;
      if (this.closing && this.closing.s === j) {
        // carry the closing pane shut: this seam goes to the far side of pane k
        const k = this.closing.k, to = k === j ? lo : hi;
        moving = step(c, to, SPLIT.release[0], SPLIT.release[1], dt) || moving;
        moving = step(b, 0, SPLIT.bendSpring[0], SPLIT.bendSpring[1], dt) || moving;
        if (Math.abs(c.x - to) < 0.75 && Math.abs(c.v) < 40) {
          const id = this.ids[k];
          this.ids.splice(k, 1); this.c.splice(j, 1); this.bend.splice(j, 1); this.gy.splice(j, 1); this.stops.splice(j, 1);
          this.closing = null;
          this.onClosed?.(id, this.stops.map((_, i) => this.c[i].x / width));
          return true;
        }
        moving = true;
      } else if (this.held === j) {
        const p = this.px;
        // past a pane's minimum: resistance; past its close point: it gives way toward nothing
        let want: number;
        if (p - lo - SPLIT.gap < SPLIT.toClose) want = lo + band(p - lo, SPLIT.bandK);
        else if (hi - p - SPLIT.gap < SPLIT.toClose) want = hi - band(hi - p, SPLIT.bandK);
        else want = bandClamp(p, minL, maxR, SPLIT.bandK);
        step(c, want, SPLIT.held[0], SPLIT.held[1], dt);
        b.x = band(p - c.x, SPLIT.bendK); b.v = 0;
        this.gy[j] += (clamp(this.py, 18, h - 18) - this.gy[j]) * Math.min(1, dt * 30);
        moving = true;
      } else {
        const to = clamp(this.stops[j] * width, minL, Math.max(minL, maxR));
        moving = step(c, to, SPLIT.release[0], SPLIT.release[1], dt) || moving;
        moving = step(b, 0, SPLIT.bendSpring[0], SPLIT.bendSpring[1], dt) || moving;
      }
    }
    return moving;
  }

  /** Pane rects with their bowed edges, in web-view coordinates. Panes narrower than 0 are skipped. */
  panes(): PaneRect[] {
    const out: PaneRect[] = [];
    for (let k = 0; k < this.n; k++) {
      const x0 = this.left(k - 1) + SPLIT.gap / 2, x1 = this.right(k) - SPLIT.gap / 2;
      if (x1 - x0 < 0.5) continue;
      out.push({
        id: this.ids[k], x0, x1,
        L: k > 0 ? { bend: this.bend[k - 1].x, gy: this.gy[k - 1] } : undefined,
        R: k < this.n - 1 ? { bend: this.bend[k].x, gy: this.gy[k] } : undefined,
      });
    }
    return out;
  }
  /** Seam centres and bows, for grab handles and the held string. */
  seams() { return this.c.map((c, j) => ({ x: c.x, bend: this.bend[j].x, gy: this.gy[j] })); }
}
