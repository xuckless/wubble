// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/desktop.tsx. Part of wubble, GPL-3.0-only.
//
// Changed: BOTTOM is the window, so the design's desktop is the window's inside: the scene fills it and the window's
// glass (tier 1, shadow 1, the Space's tint) covers all of it, square as the design's maximized window (radius 0).
// The window's move, resize, minimise and its bubble are the window manager's, so their springs, the stir of a moved
// window and the bubble are left out, as are desktop taps (the window covers the whole desktop here, so the design
// never ripples there either). New (wubble): the scene stops at rest (core/idle.ts), unless the store's `breathe` is on.
/**
 * The window behind the page: the fluid backdrop (WebGL) and the window's glass over it, with the chrome on top.
 * Its glass is the WebGL glass shader, frosting the liquid behind.
 */
import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { Scene, type GlassSurface } from '../core/gl/scene';
import { hex } from '../core/gl/util';
import { IDLE, resting } from '../core/idle';
import { current, type Store } from './model';
import { Chrome } from './chrome';
import { DesktopLayer, GlassLayer } from './layer';
import { PrivateTint } from './private';

export function Desktop({ store }: { store: Store }) {
  const s = store.state.value;
  const root = useRef<HTMLDivElement>(null), canvas = useRef<HTMLCanvasElement>(null);
  const [layer, setLayer] = useState<GlassLayer | null>(null);
  const glass = useMemo<GlassSurface>(() => ({ x: 0, y: 0, w: 0, h: 0, r: 0, tier: 1, film: 0, shadow: 1 }), []);

  // the scene, the layer, the loop
  useEffect(() => {
    const c = canvas.current!, desk = root.current!;
    const scene = new Scene(c, { palette: [...current(store.get()).sp.dye] });
    const { loop, wake } = resting(dt => { gl.sync(); scene.frame(dt); return false; }, () => store.get().appearance.breathe);
    const gl = new GlassLayer(scene, c, wake);
    scene.glass.unshift(glass);
    setLayer(gl);
    const fit = () => {
      const w = desk.clientWidth, h = desk.clientHeight;
      scene.resize(w, h);
      glass.w = w; glass.h = h;
      // resizing a canvas clears it after this frame was drawn: draw again now so it never flashes
      gl.sync();
      scene.frame(0);
      wake();
    };
    const ro = new ResizeObserver(fit); ro.observe(desk); fit();
    const move = (e: PointerEvent) => { scene.move(e.clientX, e.clientY); wake(); };
    desk.addEventListener('pointermove', move);
    const touch = () => wake();
    desk.addEventListener('pointerdown', touch);
    desk.addEventListener('pointerup', touch);
    return () => { loop.stop(); ro.disconnect(); desk.removeEventListener('pointermove', move); desk.removeEventListener('pointerdown', touch); desk.removeEventListener('pointerup', touch); scene.dispose(); };
  }, []);

  // breathing starts (or stops) at once
  useEffect(() => { layer?.wake(); }, [layer, s.appearance.breathe]);

  // the Space's colours: its dyes (a harmony or a handle may change them alone) and the glass's tint, filled in as a new
  // scene's are; its strength and grain show on the next frame
  const { sp } = current(s);
  useEffect(() => {
    if (!layer) return;
    layer.scene.setPalette([...sp.dye]);
    glass.tint = hex(sp.accent);
    layer.wake(IDLE.open);
  }, [layer, sp.dye.join(), sp.accent]);
  useEffect(() => {
    if (!layer) return;
    layer.scene.setTint(sp.theme.strength, sp.theme.grain);
    layer.wake();
  }, [layer, sp.theme.strength, sp.theme.grain]);

  return <DesktopLayer.Provider value={layer}>
    <div class="wb-desk" ref={root}>
      <canvas class="wb-desk-gl" ref={canvas} aria-hidden="true" />
      {s.private && <PrivateTint />}
      {layer && <Chrome store={store} />}
    </div>
  </DesktopLayer.Provider>;
}
