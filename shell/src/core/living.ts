// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2, src/wubble/core/living.ts.
// Part of wubble, GPL-3.0-only.
//
// Changed: the loop rests (core/idle.ts): a touch wakes it, and with nothing of its own moving (a held bubble, minis,
// pops, auto) it slows to a stop unless `breathe` says otherwise.
/**
 * The living bubble on its fluid backdrop, framework-free. Used by the start page and the wallpaper.
 * mountLiving(target, opts) → { dispose, poke, scene, body, setPalette, setActive }
 */
import { Scene } from './gl/scene';
import { Minis } from './minis';
import { SoftBody } from './softbody';
import { IDLE, resting } from './idle';
import { reducedMotion } from './physics';

export interface LivingOptions {
  palette?: string[];
  /** bubble radius as a fraction of the shorter side */
  size?: number;
  /** where the bubble sits, 0..1 */
  at?: { x: number; y: number };
  /** ambient minis rising from the bottom */
  ambient?: boolean;
  /** pokes and pops on its own (gallery preview, wallpaper hosts without input) */
  auto?: boolean;
  wobble?: number;
  onPoke?: () => void;
  onPop?: () => void;
  /** wubble: keep moving at rest (the store's breathe); read every frame */
  breathe?: () => boolean;
  /** voice bands to listen to (the bubble's rim lumps with them) */
  voice?: { live: boolean; b: { low: number; mid: number; high: number; phase: number } };
}

export function mountLiving(target: HTMLElement, o: LivingOptions = {}) {
  const canvas = document.createElement('canvas');
  canvas.style.cssText = 'position:absolute;inset:0;width:100%;height:100%;display:block;touch-action:none;cursor:pointer';
  canvas.setAttribute('aria-hidden', 'true');
  if (getComputedStyle(target).position === 'static') target.style.position = 'relative';
  target.append(canvas);

  const scene = new Scene(canvas, { palette: o.palette, ambient: 1 });
  const body = new SoftBody({ wobble: o.wobble ?? 1 });
  const minis = new Minis(scene);
  scene.bubbles.push(body.state);
  const at = o.at ?? { x: 0.5, y: 0.5 };
  let spawnT = 0.6, idle = 0;

  const layout = () => {
    const w = target.clientWidth, h = target.clientHeight;
    scene.resize(w, h);
    body.R = Math.max(40, Math.min(w, h) * (o.size ?? 0.2));
    body.home = { x: w * at.x, y: h * at.y };
    // resizing a canvas clears it after this frame was drawn: draw again now so it never flashes
    if (scene.w) scene.frame(0);
  };
  const ro = new ResizeObserver(layout);
  ro.observe(target);
  layout();

  const local = (e: PointerEvent) => { const r = canvas.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top }; };
  const onDown = (e: PointerEvent) => {
    const p = local(e);
    idle = 0; wake();
    if (minis.hit(p.x, p.y)) { o.onPop?.(); return; }
    if (body.hit(p.x, p.y)) { canvas.setPointerCapture(e.pointerId); body.down(p.x, p.y); canvas.style.cursor = 'grabbing'; }
    else { scene.ripple(p.x, p.y); minis.spawn(p.x, p.y, 4, true, 0.8); }
  };
  const onMove = (e: PointerEvent) => { const p = local(e); idle = 0; wake(); body.move(p.x, p.y); scene.move(p.x, p.y); };
  const onUp = () => {
    wake();
    const c = body.center, r = body.up();
    canvas.style.cursor = 'pointer';
    if (r === 'poke' && body.ptr) { scene.ripple(body.ptr.x, body.ptr.y, 300); scene.wave(body.state, body.ptr.x, body.ptr.y, body.R * 2.3); minis.spawn(body.ptr.x, body.ptr.y, 3, true); o.onPoke?.(); }
    if (r === 'fling') { scene.ripple(c.x, c.y, body.R * 2.4, 1.6); scene.wave(body.state, c.x, c.y, body.R * 1.6, 1.1); }
  };
  const onLeave = () => { wake(); body.leave(); scene.leave(); };
  canvas.addEventListener('pointerdown', onDown);
  canvas.addEventListener('pointermove', onMove);
  canvas.addEventListener('pointerup', onUp);
  canvas.addEventListener('pointercancel', onUp);
  canvas.addEventListener('pointerleave', onLeave);

  /** A poke from code (keyboard, preview). */
  const poke = (rim = Math.random() > 0.4) => {
    const c = body.center, a = Math.random() * Math.PI * 2;
    const x = rim ? c.x + Math.cos(a) * body.R : c.x + (Math.random() - 0.5) * body.R * 0.4;
    const y = rim ? c.y + Math.sin(a) * body.R : c.y + (Math.random() - 0.5) * body.R * 0.4;
    wake();
    body.poke(x, y);
    scene.ripple(x, y, 300);
    scene.wave(body.state, x, y, body.R * 2.3);
    minis.spawn(x, y, 3, true);
    o.onPoke?.();
  };

  let autoT = 2.2, autoN = 0;
  const { loop, wake } = resting(dt => {
    const still = reducedMotion();
    body.wobble = still ? 0 : o.wobble ?? 1;
    body.voice = o.voice?.live ? o.voice.b : null;
    body.step(dt);
    if (o.ambient !== false && !still) {
      spawnT -= dt;
      if (spawnT <= 0) { spawnT = 0.9 + Math.random() * 1.4; minis.spawn(scene.w * (0.12 + Math.random() * 0.76), scene.h + 20, 1); }
    }
    const c = body.center;
    minis.step(dt, scene.time, [{ x: c.x, y: c.y, r: body.R }]);
    idle += dt;
    if (o.auto && idle > 2) {
      autoT -= dt;
      if (autoT <= 0) {
        autoN++;
        // alternate: poke the bubble, pop a mini, ripple the liquid
        if (autoN % 3 === 2 && minis.list.length) { const m = minis.list[minis.list.length - 1]; minis.hit(m.x, m.y); }
        else poke(autoN % 2 === 0);
        // the light wanders, so the highlight and film move with no hand on it
        autoT = 2.4 + Math.random() * 1.2;
      }
      const lt = scene.time * 0.35;
      scene.move(c.x + Math.cos(lt) * body.R * 1.6, c.y - body.R * 0.9 + Math.sin(lt * 1.3) * body.R * 0.5);
    }
    scene.frame(still ? dt * 0.3 : dt);
    return body.held || minis.list.length > 0 || scene.pops.length > 0 || !!o.auto;
  }, () => !!o.breathe?.());
  loop.kick();

  return {
    scene, body, minis, poke,
    setPalette: (p: string[]) => { scene.setPalette(p); wake(IDLE.open); },
    /** wubble: a Space's strength and grain (Scene.setTint) */
    setTint: (strength: number, grain: number) => { scene.setTint(strength, grain); wake(); },
    /** pause when the page is covered */
    setActive(v: boolean) { if (v) wake(); else loop.stop(); },
    /** wubble: something changed the policy (breathe): look again */
    wake,
    dispose() {
      loop.stop(); ro.disconnect();
      canvas.removeEventListener('pointerdown', onDown);
      canvas.removeEventListener('pointermove', onMove);
      canvas.removeEventListener('pointerup', onUp);
      canvas.removeEventListener('pointercancel', onUp);
      canvas.removeEventListener('pointerleave', onLeave);
      scene.dispose(); canvas.remove();
    },
  };
}
export type Living = ReturnType<typeof mountLiving>;
