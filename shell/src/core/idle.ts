// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// wubble's own (the design's scenes never rest): the scene's idle policy, shared by the window's liquid
// (browser/desktop.tsx) and the start page's bubble (core/living.ts).
import { K, Loop, spring, step } from './physics';

// @source idle
/**
 * The scene at rest costs nothing (the roadmap's "idles at stock Chrome's cost"). The design's liquid drifts forever;
 * here a wake (the pointer, a press, the sidebar's springs, a resize, a Space, a glass surface's beam or film) holds it
 * at full speed for `hold` s, one time constant of its velocity (1 / Fluid velDiss 0.8). Then its speed springs to
 * rest on the window spring, time slows to a stop, and the loop ends on the design's rest threshold (REST), its last
 * frame left on screen. A new scene holds for `open` s, one time constant of the dye (1 / Fluid dyeDiss 0.12), so the
 * emitters fill the liquid in as they do in the design before it first rests. `breathe` (the store's Settings ›
 * Appearance, off by default) keeps the design's drift going at rest.
 */
export const IDLE = { hold: 1 / 0.8, open: 1 / 0.12, spring: K.window } as const;

/**
 * The loop of a scene under the policy: `frame(dt)` draws with time scaled by the scene's speed and returns true while
 * something of its own still has to move at full speed (a held body, bubbles in flight). `wake()` holds it awake; a
 * change of `breathe()` needs one too. New colours (a Space, its theme) wake it for `IDLE.open`, as a new scene: the
 * liquid's old dye fades on the dye's time constant while the emitters fill the new in.
 */
export function resting(frame: (dt: number) => boolean, breathe: () => boolean) {
  const speed = spring(1);
  let hold: number = IDLE.open, busy = false;
  const loop = new Loop(dt => {
    hold = Math.max(0, hold - dt);
    const on = hold > 0 || busy || breathe();
    const moving = step(speed, on ? 1 : 0, IDLE.spring[0], IDLE.spring[1], dt);
    busy = frame(dt * Math.max(0, speed.x));
    return moving || on || busy;
  });
  return { loop, wake: (time: number = IDLE.hold) => { hold = Math.max(hold, time); loop.kick(); } };
}
