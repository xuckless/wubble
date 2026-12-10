// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/layer.ts. Part of wubble, GPL-3.0-only.
//
// Changed: one layer, the window's (DesktopLayer); the web view's overlay layer (WebLayer) is TOP's native blur here.
// The scene stops at rest (browser/desktop.tsx), so a removed surface wakes it to be drawn away; `busy` is left out
// with the web view's loop that read it.
/**
 * Glass layers: DOM elements lend their rect to a WebGL glass surface drawn underneath them.
 * The element keeps its content and events (DOM); the material (refraction, rim, film, waves,
 * beam, voice glow) comes from the shader. This is the Wubble split: DOM for content, GL for material.
 */
import { createContext } from 'preact';
import { useContext, useEffect, useRef } from 'preact/hooks';
import type { GlassSurface, Scene } from '../core/gl/scene';

// @source glass-layer
export class GlassLayer {
  private items = new Map<GlassSurface, HTMLElement>();
  /** set by the owner: the canvas the scene draws on, for coordinates */
  constructor(public scene: Scene, public canvas: HTMLCanvasElement, private kick: () => void = () => {}) {}
  add(el: HTMLElement, s: GlassSurface) { this.items.set(s, el); this.scene.glass.push(s); this.kick(); }
  remove(s: GlassSurface) { this.items.delete(s); const i = this.scene.glass.indexOf(s); if (i >= 0) this.scene.glass.splice(i, 1); this.kick(); }
  /** Copy every element's on-screen rect (transforms included) into its surface. Call once per frame. */
  sync() {
    const c = this.canvas.getBoundingClientRect();
    for (const [s, el] of this.items) {
      const r = el.getBoundingClientRect();
      s.x = r.left - c.left; s.y = r.top - c.top; s.w = r.width; s.h = r.height;
      if (!el.isConnected || !r.width) s.alpha = 0;
    }
  }
  wake() { this.kick(); }
}

export const DesktopLayer = createContext<GlassLayer | null>(null);

/**
 * Give an element a WebGL glass surface. Returns the surface so the caller can drive its
 * film, beam, voice and waves.
 */
export function useGlass(ref: { current: HTMLElement | null }, init: Partial<GlassSurface>) {
  const layer = useContext(DesktopLayer);
  const surf = useRef<GlassSurface>({ x: 0, y: 0, w: 0, h: 0, r: 12, tier: 0, film: 0, alpha: 1, shadow: 0.6, ...init });
  useEffect(() => {
    if (!layer || !ref.current) return;
    layer.add(ref.current, surf.current);
    return () => layer.remove(surf.current);
  }, [layer]);
  return { surface: surf.current, layer };
}
