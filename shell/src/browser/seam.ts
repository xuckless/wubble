// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/seam.ts. Part of wubble, GPL-3.0-only.
//
// Changed: the bowed string's curve is bow.ts's (one owner with the edge tables, as wubble 0.6.6's bow.rs), and
// `ride` is gone: the sidebar's sections and the page's edge follow the string's edge table (bow.ts edgeTable, as
// 0.6.6's seam.rs did), so they bow exactly along the drawn string. `clip` returns the drawn string alone: the page's
// outline is split.ts stringRect with this string's Bow (the design's chrome.tsx does the same).
/**
 * The rubber-string seam between the sidebar and the web view (from the canvas's Room to play,
 * rebuilt). Framework-free: feed it the pointer, step it, read `w` (sidebar width), `bend`
 * (how far the string bows at the grab point) and `gy` (the grab height).
 *
 * Three sidebar modes share one width spring: extended (200–340, resizable), rail (56), hidden (0).
 * Dragging the seam past the minimum rubber-bands, and pulling further snaps to the rail (and back),
 * so the modes are reached by the same gesture as resizing.
 */
import { K, band, bandClamp, clamp, spring, step } from '../core/physics';
import { chrome } from '../core/tokens';
import { bowPoints, cubics } from './bow';
import type { SidebarMode } from './model';

// @source seam
export const SEAM = {
  min: chrome.sidebarMin, max: chrome.sidebarMax, rail: chrome.rail,
  bandK: 34,            // width rubber band past min/max
  bendK: 70,            // the string's bow saturates at 70 px
  toRail: 128,          // releasing narrower than this snaps to the rail
  toHidden: 22,         // …and narrower than this hides the sidebar
  fromRail: 150,        // pulling a rail wider than this snaps back to extended
  held: K.seamHeld, release: K.seamRelease, bendSpring: K.seamBend, contents: K.contents,
} as const;

export class Seam {
  w = spring(chrome.sidebarDefault);
  bend = spring();
  contents = spring(chrome.sidebarDefault);
  gy = 0;
  held = false;
  px = 0; py = 0;
  saved: number = chrome.sidebarDefault;
  mode: SidebarMode = 'extended';
  /** the rail's width: wider where the system's own traffic lights stand in it (macOS, chrome.railNative) */
  rail: number = SEAM.rail;
  private heldMode: SidebarMode = 'extended';

  targetFor(mode: SidebarMode) { return mode === 'extended' ? this.saved : mode === 'rail' ? this.rail : 0; }

  setMode(mode: SidebarMode, kick = true) {
    if (mode === this.mode) return;
    // the string twangs in the direction of travel
    if (kick) this.bend.v += (this.targetFor(mode) > this.w.x ? 1 : -1) * 260;
    this.mode = mode;
  }

  grab(px: number, py: number, h: number) { this.held = true; this.px = px; this.py = py; this.gy = clamp(py, 18, h - 18); this.heldMode = this.mode; }
  drag(px: number, py: number) { this.px = px; this.py = py; }
  /** Returns the mode the release settles into. */
  release(): SidebarMode {
    this.held = false;
    const raw = this.px - chrome.inset;
    if (raw < SEAM.toHidden && this.heldMode !== 'extended') this.mode = 'hidden';
    // from the rail, the snap point moves out to fromRail, matching what step() shows while held
    else if (raw < (this.heldMode === 'rail' ? SEAM.fromRail : SEAM.toRail)) this.mode = 'rail';
    else { this.mode = 'extended'; this.saved = clamp(this.w.x, SEAM.min, SEAM.max); }
    return this.mode;
  }

  /** `h`: window inner height. Returns true while anything moves. */
  step(dt: number, h: number) {
    let moving = false;
    if (this.held) {
      const raw = this.px - chrome.inset;
      // while held: past the minimum it resists, and beyond the snap point it's already the rail
      const want = raw < (this.heldMode === 'rail' ? SEAM.fromRail : SEAM.toRail)
        ? bandClamp(raw, this.rail, this.rail, SEAM.bandK)
        : bandClamp(raw, SEAM.min, SEAM.max, SEAM.bandK);
      step(this.w, want, SEAM.held[0], SEAM.held[1], dt);
      // the string bows toward the pointer at the grab height
      this.bend.x = band(this.px - (chrome.inset + this.w.x + 4), SEAM.bendK); this.bend.v = 0;
      this.gy += (clamp(this.py, 18, h - 18) - this.gy) * Math.min(1, dt * 30);
      moving = true;
    } else {
      moving = step(this.w, this.targetFor(this.mode), SEAM.release[0], SEAM.release[1], dt) || moving;
      moving = step(this.bend, 0, SEAM.bendSpring[0], SEAM.bendSpring[1], dt) || moving;
    }
    // follow-through: contents settle a beat after the seam
    moving = step(this.contents, this.w.x, SEAM.contents[0], SEAM.contents[1], dt) || moving;
    this.contents.x = clamp(this.contents.x, this.w.x - 40, this.w.x + 8);
    return moving;
  }

  /**
   * The drawn string (in the web view's coordinates, height `lh`, corner radius `r`): the page's own border, its
   * left edge bowed at the grab point, with both corners so the light wraps round them.
   */
  clip(a: number, lh: number, r: number, gyLocal: number) {
    const f = (n: number) => n.toFixed(2);
    const g = clamp(gyLocal, r + 4, lh - r - 4), top = r, bot = lh - r;
    const up = cubics(bowPoints('seam', a, this.bend.x, top, g, bot).reverse());
    return `M${f(a + r)} ${lh} Q${f(a)} ${lh} ${f(a)} ${f(bot)} ${up} Q${f(a)} 0 ${f(a + r)} 0`;
  }
}
