// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/seam.ts. Part of wubble, GPL-3.0-only.
//
// Changed: only the sidebar's width springs are here. The rubber string itself (grab, drag, release, the bow, ride
// and the bowed clip) is left out until seams land; the page is the host's layer, clipped to a rounded rect.
/**
 * The seam between the sidebar and the web view. Framework-free: step it, read `w` (sidebar width) and `contents`
 * (the sidebar's box, a beat behind).
 *
 * Three sidebar modes share one width spring: extended (200–340), rail (56), hidden (0).
 */
import { K, clamp, spring, step } from '../core/physics';
import { chrome } from '../core/tokens';
import type { SidebarMode } from './model';

// @source seam
export const SEAM = {
  min: chrome.sidebarMin, max: chrome.sidebarMax, rail: chrome.rail,
  release: K.seamRelease, contents: K.contents,
} as const;

export class Seam {
  w = spring(chrome.sidebarDefault);
  contents = spring(chrome.sidebarDefault);
  saved: number = chrome.sidebarDefault;
  mode: SidebarMode = 'extended';

  targetFor(mode: SidebarMode) { return mode === 'extended' ? this.saved : mode === 'rail' ? SEAM.rail : 0; }

  /** Returns true while anything moves. */
  step(dt: number) {
    let moving = step(this.w, this.targetFor(this.mode), SEAM.release[0], SEAM.release[1], dt);
    // follow-through: contents settle a beat after the seam
    moving = step(this.contents, this.w.x, SEAM.contents[0], SEAM.contents[1], dt) || moving;
    this.contents.x = clamp(this.contents.x, this.w.x - 40, this.w.x + 8);
    return moving;
  }
}
