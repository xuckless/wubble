// Ported 1:1 from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2, src/wubble/core/softbody.ts.
// Part of wubble, GPL-3.0-only.
/**
 * The Wubble logo as a soft body: a ring of RING_N radial springs coupled to their neighbours
 * (surface tension) and to the mean (volume), a centre that leans toward the pointer and can be
 * dragged and flung, and a W that squashes and wobbles inside it.
 * Framework-free: call `step(dt)` every frame and hand `state` to the Scene.
 */
import { RING_N, type BubbleState } from './gl/scene';
import { band, clamp, step, spring, Velocity } from './physics';

export interface SoftBodyOptions { wobble?: number; radius?: number }

// @source softbody
export class SoftBody {
  ring = new Float32Array(RING_N);
  private vel = new Float32Array(RING_N);
  private acc = new Float32Array(RING_N);
  readonly th = Float32Array.from({ length: RING_N }, (_, i) => -Math.PI + (Math.PI * 2 * i) / RING_N); // matches the shader's sampling
  home = { x: 0, y: 0 };
  R: number;
  cx = spring(); cy = spring();
  private wsx = spring(1); private wsy = spring(1); private wr = spring(); private wx = spring(); private wy = spring();
  swirl = spring();
  /** where the face looks: yaw and pitch, radians */
  yaw = spring(); pitch = spring();
  t = 0;
  wobble: number;
  ptr: { x: number; y: number } | null = null;
  /** voice bands while listening (see core/voice.ts); null when not */
  voice: { low: number; mid: number; high: number; phase: number } | null = null;
  held = false; dragging = false;
  private start = { x: 0, y: 0 };
  private grab = { x: 0, y: 0 };
  private v = new Velocity();
  state: BubbleState;

  constructor(o: SoftBodyOptions = {}) {
    this.R = o.radius ?? 180;
    this.wobble = o.wobble ?? 1;
    this.state = { x: 0, y: 0, r: this.R, ring: this.ring, body: 1, w: { inv: [1, 0, 0, 1], off: [60, 65], scale: this.R / 51 }, seed: Math.random() * 10 };
  }

  get center() { return { x: this.home.x + this.cx.x, y: this.home.y + this.cy.x }; }

  /** Is (x, y) on the bubble? (with a little slack) */
  hit(x: number, y: number, slack = 16) {
    const c = this.center, dx = x - c.x, dy = y - c.y;
    return dx * dx + dy * dy < (this.R + slack) ** 2;
  }

  /** A tap. Near the middle it squashes the W; on the rim it dents where you touched. */
// @source softbody-poke
  poke(x: number, y: number, strength = 1) {
    const c = this.center, dx = x - c.x, dy = y - c.y, dist = Math.hypot(dx, dy) || 1;
    if (dist < this.R * 0.55) {
      this.wsy.v -= 7 * strength; this.wsx.v += 6 * strength; this.wr.v += Math.sign(dx || 1) * 90 * strength;
      for (let i = 0; i < RING_N; i++) this.vel[i] += -260 * strength * Math.cos(2 * (this.th[i] - Math.PI / 2));
    } else {
      const phi = Math.atan2(dy, dx);
      for (let i = 0; i < RING_N; i++) { const cs = Math.cos(this.th[i] - phi); if (cs > 0) this.vel[i] -= 1100 * strength * cs ** 4; }
      this.cx.v -= (dx / dist) * 160 * strength; this.cy.v -= (dy / dist) * 160 * strength;
      this.wx.v -= (dx / dist) * 60 * strength; this.wy.v -= (dy / dist) * 60 * strength;
    }
    this.swirl.v += 2.6 * strength;
  }

  down(x: number, y: number) {
    this.held = true; this.dragging = false;
    this.start = { x, y };
    const c = this.center;
    this.grab = { x: x - c.x, y: y - c.y };
    this.v.reset(); this.v.push(x, y);
    this.ptr = { x, y };
  }
  move(x: number, y: number) {
    this.ptr = { x, y };
    if (this.held) {
      this.v.push(x, y);
      if (!this.dragging && Math.abs(x - this.start.x) + Math.abs(y - this.start.y) > 8) this.dragging = true;
    }
  }
  /** Returns 'poke' if it was a tap, 'fling' if dragged. */
// @source softbody-fling
  up(): 'poke' | 'fling' | null {
    if (!this.held) return null;
    this.held = false;
    if (this.dragging) {
      this.dragging = false;
      const f = this.v.get();
      // fling: the centre keeps the release speed, rubber-banded back home
      this.cx.v += clamp(f.x, -2400, 2400) * 0.35; this.cy.v += clamp(f.y, -2400, 2400) * 0.35;
      this.swirl.v += Math.min(6, Math.hypot(f.x, f.y) / 400);
      // the far side catches up: a wobble opposite the throw
      const a = Math.atan2(f.y, f.x), amt = Math.min(1, Math.hypot(f.x, f.y) / 1600);
      for (let i = 0; i < RING_N; i++) this.vel[i] -= 700 * amt * Math.cos(this.th[i] - a);
      return 'fling';
    }
    if (this.ptr) this.poke(this.ptr.x, this.ptr.y);
    return 'poke';
  }
  leave() { if (!this.held) this.ptr = null; }

  /** Advance. Returns false once everything is at rest (the ambient wobble never fully rests). */
// @source softbody-step
  step(dt: number) {
    this.t += dt;
    const t = this.t, wob = this.wobble, ptr = this.ptr, R = this.R;
    // centre: rubber-band after the pointer while dragged, else lean toward it and breathe
    if (this.dragging && ptr) {
      step(this.cx, band(ptr.x - this.start.x, 120), 420, 28, dt);
      step(this.cy, band(ptr.y - this.start.y, 120), 420, 28, dt);
    } else {
      let tx = 0, ty = 0;
      if (ptr) { tx = clamp((ptr.x - this.home.x) * 0.035, -22, 22); ty = clamp((ptr.y - this.home.y) * 0.035, -22, 22); }
      ty += Math.sin(t * 1.1) * 6 * wob;
      step(this.cx, tx, 260, 10, dt); step(this.cy, ty, 260, 10, dt);
    }
    // ring: target shape (ambient wobble + drag stretch), spring to it, couple to neighbours, keep volume
    let dragA = 0, dragAmt = 0;
    if (this.dragging && ptr) {
      const c = this.center, ddx = ptr.x - c.x, ddy = ptr.y - c.y;
      dragA = Math.atan2(ddy, ddx);
      dragAmt = Math.min(R * 0.4, Math.hypot(ddx - this.grab.x * 0.6, ddy - this.grab.y * 0.6) * 0.3 + Math.hypot(this.cx.v, this.cy.v) * 0.01);
    }
    // speed stretches the body along its travel; volume is kept by the mean term
    const sv = Math.hypot(this.cx.v, this.cy.v), sa = Math.atan2(this.cy.v, this.cx.v), sAmt = Math.min(R * 0.14, sv * 0.012);
    let mean = 0;
    for (let i = 0; i < RING_N; i++) mean += this.ring[i];
    mean /= RING_N;
    for (let i = 0; i < RING_N; i++) {
      const th = this.th[i];
      let target = R * 0.022 * wob * (Math.sin(2 * th + t * 1.4) * 0.6 + Math.sin(3 * th - t * 0.9) * 0.4);
      if (dragAmt) { const cs = Math.cos(th - dragA); target += dragAmt * (cs > 0 ? cs ** 3 : 0) - dragAmt * 0.18 * Math.sin(th - dragA) ** 2; }
      if (sAmt > 0.2) target += sAmt * (Math.cos(2 * (th - sa)));
      // @source softbody-listen
      // listening: the bands become lumps travelling round the rim (low = 2 broad lobes, mid = 3, high = 5 small ones)
      const vb = this.voice;
      if (vb) target += R * (0.05 * vb.low * Math.sin(2 * th + vb.phase) + 0.035 * vb.mid * Math.sin(3 * th - vb.phase * 1.3 + 1) + 0.018 * vb.high * Math.sin(5 * th + vb.phase * 2.1 + 2));
      const prev = this.ring[(i + RING_N - 1) % RING_N], next = this.ring[(i + 1) % RING_N];
      this.acc[i] = -180 * (this.ring[i] - target) - 6 * this.vel[i] + 140 * (prev + next - 2 * this.ring[i]) - 60 * mean;
    }
    for (let i = 0; i < RING_N; i++) {
      this.vel[i] += this.acc[i] * dt;
      this.ring[i] = clamp(this.ring[i] + this.vel[i] * dt, -R * 0.45, R * 0.6);
    }
    // W: squash springs, lean toward the pointer, a little bob
    step(this.wsx, 1, 420, 11, dt); step(this.wsy, 1, 420, 11, dt); step(this.wr, 0, 300, 9, dt);
    let wtx = 0, wty = 0;
    if (ptr) { wtx = clamp((ptr.x - this.center.x) * 0.012, -5, 5); wty = clamp((ptr.y - this.center.y) * 0.012, -5, 5); }
    if (this.dragging) { wtx = -this.cx.x * 0.04; wty = -this.cy.x * 0.04; }
    step(this.wx, wtx, 200, 12, dt); step(this.wy, wty + Math.sin(t * 2.2) * 0.8 * wob, 200, 12, dt);
    // @source softbody-face
    // the face turns toward the cursor: up to ±0.45 rad, saturating smoothly with distance, on a quick
    // spring with a touch of lag (k 170, c 17 ≈ ζ 0.65: one small overshoot as it arrives)
    let fy = 0, fp = 0;
    if (ptr) {
      const dx = (ptr.x - this.center.x) / (R * 2.2), dy = (ptr.y - this.center.y) / (R * 2.2);
      fy = Math.tanh(dx) * 0.45; fp = Math.tanh(dy) * 0.45;
    } else { fy = Math.sin(t * 0.23) * 0.12 * wob; fp = Math.sin(t * 0.17 + 1) * 0.08 * wob; }
    if (this.dragging) { fy = -Math.tanh(this.cx.v / 900) * 0.4; fp = -Math.tanh(this.cy.v / 900) * 0.4; } // it looks back as it's dragged
    step(this.yaw, fy, 170, 17, dt); step(this.pitch, fp, 170, 17, dt);
    // swirl decays, the film keeps a slow drift
    this.swirl.v *= Math.exp(-dt * 1.4);
    this.swirl.x += this.swirl.v * dt;

    // out to the renderer
    const c = this.center, s = this.state;
    s.x = c.x; s.y = c.y; s.r = R; s.swirl = this.swirl.x;
    s.face = [this.yaw.x, this.pitch.x];
    const rot = (this.wr.x * 0.12 * Math.PI) / 180, cs = Math.cos(rot), sn = Math.sin(rot);
    const sx = this.wsx.x, sy = this.wsy.x;
    // forward M = R(rot)·S(sx, sy); inverse = S⁻¹·R(−rot); column-major for GLSL
    const i00 = cs / sx, i01 = sn / sx, i10 = -sn / sy, i11 = cs / sy;
    s.w = { inv: [i00, i10, i01, i11], off: [60 + this.wx.x, 65 + this.wy.x], scale: R / 51 };
    return true;
  }
}
