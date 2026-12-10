// Ported 1:1 from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2, src/wubble/core/squeeze.ts.
// Changed: the calm setting is the store's (physics.ts appearance).
/**
 * Squeeze: what a press feels like everywhere in Wubble. The thing under the finger is a rubber pad, not
 * a switch: it gives at once, keeps sinking a little for as long as it is held, and when let go it comes
 * back with one soft rebound. Area is kept (the short axis gives, the long axis bulges), so it reads as
 * something dense being squeezed rather than something shrinking.
 *
 * One delegated listener serves every `.wb-press` and `[data-squeeze]` inside the host. It writes the
 * CSS `scale` property, which composes with any `transform` a spring already owns, so tab rows, knobs
 * and the window can be squeezed while they move.
 */
import { LIST_CALM, Loop, appearance, clamp, reducedMotion, spring, step, type Spring } from './physics';

// @source squeeze
export const SQUEEZE = {
  give: 0.07,            // the pressed axis gives 7% of its length…
  giveMin: 1.5, giveMax: 5, // …but never less than 1.5 px or more than 5 px
  bulgeMax: 4,           // the other axis bulges to keep area, at most 4 px
  sink: 0.55,            // held, it sinks this much further…
  sinkTau: 0.45,         // …approaching it with this time constant (s): the slow give of foam
  held: [420, 40] as const,    // down: quick and critically damped, a finger meets resistance
  release: [230, 13] as const, // up: ζ ≈ 0.43, one visible rebound and then rest
} as const;

interface Body { el: HTMLElement; a: Spring; b: Spring; ta: number; tb: number; held: boolean; t: number; vertical: boolean }

/** Attach to a host element. Returns a function that detaches. */
export function squeeze(host: HTMLElement) {
  const bodies = new Map<HTMLElement, Body>();
  const loop = new Loop(dt => {
    let moving = false;
    for (const [el, o] of bodies) {
      if (!el.isConnected) { bodies.delete(el); continue; }
      let m: boolean;
      if (o.held) {
        o.t += dt;
        const deep = 1 + SQUEEZE.sink * (1 - Math.exp(-o.t / SQUEEZE.sinkTau));
        m = step(o.a, 1 - (1 - o.ta) * deep, SQUEEZE.held[0], SQUEEZE.held[1], dt);
        m = step(o.b, 1 + (o.tb - 1) * deep, SQUEEZE.held[0], SQUEEZE.held[1], dt) || m;
        m = true; // it keeps sinking while held
      } else {
        m = step(o.a, 1, SQUEEZE.release[0], SQUEEZE.release[1], dt);
        m = step(o.b, 1, SQUEEZE.release[0], SQUEEZE.release[1], dt) || m;
      }
      const sx = o.vertical ? o.b.x : o.a.x, sy = o.vertical ? o.a.x : o.b.x;
      if (m) el.style.scale = `${sx.toFixed(4)} ${sy.toFixed(4)}`;
      else { el.style.scale = ''; bodies.delete(el); }
      moving = moving || m;
    }
    return moving;
  });

  const down = (e: PointerEvent) => {
    if (e.button !== 0 || reducedMotion() || appearance.calm) return;
    const el = (e.target as HTMLElement).closest?.<HTMLElement>('.wb-press, [data-squeeze]');
    if (!el || !host.contains(el) || (el as HTMLButtonElement).disabled) return;
    const w = el.offsetWidth, h = el.offsetHeight;
    if (!w || !h) return;
    // pressed from above: the height gives and the width bulges, unless the thing is a tall strip
    const vertical = h <= w * 1.5;
    const short = vertical ? h : w, long = vertical ? w : h;
    // rows in a list, menu or dropdown give 15% less than a free-standing control
    const soft = el.matches('[role=tab], [role=option], [role=menuitem], [role=radio]') ? LIST_CALM : 1;
    const give = clamp(short * SQUEEZE.give, SQUEEZE.giveMin, SQUEEZE.giveMax) * soft;
    const ta = 1 - give / short;
    const tb = 1 + Math.min(1 / ta - 1, SQUEEZE.bulgeMax / long);
    const o = bodies.get(el) ?? { el, a: spring(1), b: spring(1), ta, tb, held: true, t: 0, vertical };
    Object.assign(o, { ta, tb, held: true, t: 0, vertical });
    bodies.set(el, o);
    loop.kick();
  };
  const up = () => { for (const o of bodies.values()) o.held = false; loop.kick(); };

  host.addEventListener('pointerdown', down);
  addEventListener('pointerup', up);
  addEventListener('pointercancel', up);
  addEventListener('blur', up);
  return () => {
    loop.stop();
    host.removeEventListener('pointerdown', down);
    removeEventListener('pointerup', up);
    removeEventListener('pointercancel', up);
    removeEventListener('blur', up);
    for (const el of bodies.keys()) el.style.scale = '';
  };
}
