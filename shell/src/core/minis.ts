// Ported 1:1 from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2, src/wubble/core/minis.ts.
// Part of wubble, GPL-3.0-only.
/**
 * Little bubbles: born from a point (a touch, a confirmation), they rise with buoyancy,
 * wander, get pushed off obstacles (the big bubble) and pop when their film runs out.
 * Framework-free; feeds BubbleState and pops into a Scene.
 */
import type { BubbleState, Scene } from './gl/scene';

export interface Mini { x: number; y: number; vx: number; vy: number; r: number; age: number; life: number; ph: number; born: number; b: BubbleState }

// @source minis
export class Minis {
  list: Mini[] = [];
  max = 36;
  constructor(private scene: Scene) {}

  /** `burst` throws them outward; otherwise they drift up gently. */
  spawn(x: number, y: number, n: number, burst = false, size = 1) {
    for (let i = 0; i < n; i++) {
      const a = -Math.PI / 2 + (Math.random() - 0.5) * (burst ? 2.6 : 0.6);
      const sp = burst ? 140 + Math.random() * 160 : 20 + Math.random() * 30;
      const r = (6 + Math.random() * 14) * size;
      const b: BubbleState = { x, y, r: 0, body: 0, alpha: 1, seed: Math.random() * 50, swirl: 0 };
      this.list.push({ x, y, vx: Math.cos(a) * sp, vy: Math.sin(a) * sp, r, age: 0, life: 3 + Math.random() * 3.5, ph: Math.random() * 6.28, born: 0, b });
      this.scene.bubbles.push(b);
    }
    while (this.list.length > this.max) this.remove(0, false);
  }

  /** Pop whichever mini is under (x, y). Returns true if one popped. */
  hit(x: number, y: number) {
    for (let i = this.list.length - 1; i >= 0; i--) {
      const m = this.list[i];
      if ((x - m.x) ** 2 + (y - m.y) ** 2 < (m.r + 8) ** 2) {
        this.remove(i, true, Math.atan2(y - m.y, x - m.x));
        return true;
      }
    }
    return false;
  }

  private remove(i: number, pop: boolean, angle = -Math.PI / 2) {
    const m = this.list[i];
    if (pop) this.scene.pop(m.x, m.y, m.r, angle);
    this.list.splice(i, 1);
    const j = this.scene.bubbles.indexOf(m.b);
    if (j >= 0) this.scene.bubbles.splice(j, 1);
  }

  /** `avoid`: circles the minis are pushed off. */
  step(dt: number, t: number, avoid: { x: number; y: number; r: number }[] = [], top = -40) {
    for (let i = this.list.length - 1; i >= 0; i--) {
      const m = this.list[i];
      m.age += dt; m.born = Math.min(1, m.born + dt * 5);
      // buoyancy, drag, a sideways wander
      m.vy -= 38 * dt; m.vy *= Math.exp(-dt * 0.9); m.vx *= Math.exp(-dt * 1.4);
      m.x += (m.vx + Math.sin(t * 2 + m.ph) * 14) * dt; m.y += m.vy * dt;
      for (const o of avoid) {
        const bx = m.x - o.x, by = m.y - o.y, bd = Math.hypot(bx, by), minD = o.r + m.r + 4;
        if (bd < minD && bd > 0) { const push = minD - bd; m.x += (bx / bd) * push; m.y += (by / bd) * push; m.vx += (bx / bd) * push * 6; }
      }
      if (m.age > m.life || m.y < top) { this.remove(i, m.y > top + 20); continue; }
      const born = 1 - (1 - m.born) ** 3;
      const b = m.b;
      b.x = m.x; b.y = m.y;
      b.r = m.r * born * (1 + Math.sin(m.age * 6 + m.ph) * 0.04);
      b.swirl = m.age * 0.8;
    }
  }

  clear() { for (let i = this.list.length - 1; i >= 0; i--) this.remove(i, false); }
}
