// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Middle-click autoscroll's pointer in TOP, ported from wubble 0.6.6 (tag v0.6.6, crates/wubble-ui/ui/components/
// autoscroll-cursor.slint and kit/overlay/b/b-autoscroll.slint, the owner's own; the design has none): the system pointer
// is hidden over the page while autoscroll runs (the host, engine/src/wubble/autoscroll.cc), and this draws wubble's in
// its place. Where autoscroll began, the film ring (lit) round a small ink centre; at the pointer a small knob-dot while
// the page holds still, and while it scrolls the chevron in mist pointing the way, stretched along its length with the
// speed and thinned across to keep its area (the shell's stretch spring and squashOf, springing toward the target the
// store publishes: autoscroll.rs `Pointer`). The store decides whether it shows (Surface::Autoscroll, `Session::
// autoscroll`); it draws only, and takes no input: it says it is in (overlay.open, no panels) and out
// (overlay.close {done: true}, there is nothing to animate out).
import { useEffect, useRef } from 'preact/hooks';
import { request } from '../bridge';
import { K, Loop, reducedMotion, spring, squashOf, step } from '../core/physics';
import type { State } from './model';
import './autoscroll.css';

interface At { x: number; y: number }
type Direction = 'N' | 'NE' | 'E' | 'SE' | 'S' | 'SW' | 'W' | 'NW';
/** autoscroll.rs Pointer, as serde writes it: `state` is Autoscroll (Off never published). */
export interface Pointer {
  state: 'Off' | { Still: { anchor: At } } | { Moving: { anchor: At; direction: Direction } };
  at: At; heading: number; stretch: number;
}

/** The arrow at rest: 0.6.6's Shell.autoscroll-arrow-length and -width (the chevron's strokes fill this box). */
const ARROW = { length: 18, width: 14 } as const;
/** The chevron's strokes span 6..18 across and 9..15 down of the 24 grid. */
const BOX = '6 9 12 6';
/** The chevron: lucide's chevron-down (icons.tsx `chevron`), as a path, so its box stretches with the speed. */
const CHEVRON = 'm6 9 6 6 6-6';

export function AutoscrollCursor({ s }: { s: State }) {
  const p = s.autoscroll, phase = s.surfaces.Autoscroll;
  useEffect(() => { if (phase === 'Opening') request('overlay.open', { surface: 'Autoscroll', panels: [] }); }, [phase]);
  useEffect(() => { if (phase === 'Closing') request('overlay.close', { surface: 'Autoscroll', done: true }); }, [phase]);
  const moving = !!p && typeof p.state === 'object' && 'Moving' in p.state;
  // the arrow's length factor, springing toward the store's target (1 while the page holds still)
  const length = useRef(spring(1)), arrow = useRef<SVGSVGElement>(null), target = useRef(1);
  const draw = () => {
    const el = arrow.current, stretch = length.current.x;
    if (!el) return;
    el.setAttribute('width', String(ARROW.width * squashOf(stretch)));
    el.setAttribute('height', String(ARROW.length * stretch));
  };
  const loop = useRef(new Loop(dt => { const more = step(length.current, target.current, K.stretch[0], K.stretch[1], dt); draw(); return more; }));
  target.current = moving && p ? p.stretch : 1;
  useEffect(() => {
    if (reducedMotion()) { length.current.x = target.current; length.current.v = 0; draw(); } else loop.current.kick();
  }, [moving, p?.stretch]);
  useEffect(() => { if (!moving) { length.current = spring(1); } }, [moving]);
  if (!p || p.state === 'Off' || (phase !== 'Opening' && phase !== 'Open')) return null;
  const { anchor } = 'Still' in p.state ? p.state.Still : p.state.Moving;
  const at = (a: At) => ({ left: a.x, top: a.y });
  const stretch = length.current.x;
  return <>
    <div class="wb-as-ring wb-film wb-on" style={at(anchor)} />
    {!moving && <div class="wb-as-dot" style={at(p.at)} />}
    {moving && <div class="wb-as-arrow" style={{ ...at(p.at), rotate: `${p.heading}deg` }}>
      <svg ref={arrow} width={ARROW.width * squashOf(stretch)} height={ARROW.length * stretch} viewBox={BOX} preserveAspectRatio="none" fill="none"
        stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={CHEVRON} /></svg>
    </div>}
  </>;
}
