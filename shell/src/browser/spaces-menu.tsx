// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The Spaces popup in TOP, ported from wubble 0.6.6 (crates/wubble-ui/ui/kit/chrome/spaces-menu.slint SpacesMenu, its
// wiring in ui/app.slint and ui/components/sidebar.slint; owner, 2026-11-19: the "^" "opens up popup with all the saved
// spaces ... and a sticky new session inside that popup"). The design has no Spaces menu: it is the touch kit's Menu
// (xuckless/the-wallpaper-project, pixl-playroom, d0dada2, src/wubble/pages/touch.tsx Menu: thick glass, the rows, the
// one highlight; its CSS in ../pages/touch.css) with the settings Select's check column (pages/settings.tsx Select),
// opening above its trigger as the Select does near the page's end (`.st-menu.up`), MENU.gap over the switcher's box
// (`anchor`, in the window), growing from the "^"'s centre. Its lines: every Space in order, its icon then its name, the
// current one checked in its own colour; at most CMD.rows show, the rest scroll. Under them, after the menu's rule, the
// sticky New Space row. One highlight follows the pointer and the keys (Up/Down wrap over both parts, Enter or Space
// picks, Escape and Tab close); a press outside the panel closes it.
// Its life is the store's (Surface::Spaces, driven by ../overlay.tsx): it enters, then reports its panel (`onDone`);
// it leaves when the host says closing (`leaving`), then says so (`onDone`). A pick is the store's (ActivateSpace,
// CreateSpace), then the popup closes through it.
// Left out: 0.6.6's dustbin on an agent Space's row (the store has no shell action that deletes a Space), the design's
// scroll thumb (the list scrolls natively), a tab dragged onto a row, and following a window resize while open.
import type { RefObject } from 'preact';
import { useEffect, useLayoutEffect, useState } from 'preact/hooks';
import { request } from '../bridge';
import { clamp } from '../core/physics';
import { space as gaps } from '../core/tokens';
import { MENU } from '../pages/touch-kit';
import { CMD } from './command';
import { Icon } from './icons';
import { act, type Store } from './model';
import { SpaceGlyph } from './tabs';

/** `.tp-mrow`'s height, `.tp-menu`'s width, and the switcher's tile (the "^" is its last). */
const ROW = 36, WIDTH = 236, TILE = 36;

export interface Rect { x: number; y: number; width: number; height: number }

export function SpacesMenu({ store, anchor, leaving, panel, onDone }: {
  store: Store; anchor: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const s = store.state.value;
  const [hl, setHl] = useState({ i: -1, jump: true });
  // in after two frames, so the panel is drawn small before it grows (the design's usePresence)
  const [entered, setEntered] = useState(false);
  useLayoutEffect(() => {
    let r2 = 0;
    const r1 = requestAnimationFrame(() => { r2 = requestAnimationFrame(() => setEntered(true)); });
    return () => { cancelAnimationFrame(r1); cancelAnimationFrame(r2); };
  }, []);
  useEffect(() => { panel.current?.focus(); }, []);
  const shown = entered && !leaving;

  const close = () => request('overlay.close', { surface: 'Spaces' });
  // the lines, in order: every Space, then New Space
  const lines = [...s.spaces.map((_, i) => () => { if (i !== s.space) act.space(s, i); }), () => act.newSpace(s)];
  const sticky = lines.length - 1;
  const pick = (i: number) => { lines[i](); close(); };
  const light = (i: number) => setHl(h => ({ i, jump: h.i < 0 }));
  const go = (d: 1 | -1) => {
    const i = hl.i < 0 ? (d > 0 ? 0 : sticky) : (hl.i + d + lines.length) % lines.length;
    light(i);
    panel.current?.querySelectorAll('.tp-mrow')[i]?.scrollIntoView({ block: 'nearest' });
  };
  /** The kit menu's keys; Tab closes and goes on. */
  const KEYS: Record<string, () => unknown> = {
    ArrowDown: () => go(1), ArrowUp: () => go(-1), Enter: () => hl.i >= 0 && pick(hl.i), ' ': () => hl.i >= 0 && pick(hl.i),
    Escape: close, Tab: close,
  };

  const left = clamp(anchor.x, gaps[2], innerWidth - WIDTH - gaps[2]);
  // grows from the "^": the switcher's last tile, after the current Space's (beside it, or under it on the rail)
  const origin = `${anchor.x + anchor.width - TILE / 2 - left}px calc(100% + ${anchor.height - TILE / 2 + MENU.gap}px)`;
  const delay = (i: number) => ({ transitionDelay: shown ? `${MENU.first + i * MENU.stagger}ms` : '0ms' });
  const lit = (on: boolean) => `tp-menu-hl${on ? ' on' : ''}${hl.jump ? ' jump' : ''}`;
  return <div class="wb-spaces-layer" onPointerDown={e => { if (e.target === e.currentTarget) close(); }}>
    <div ref={panel} tabIndex={-1} role="menu" aria-label="Switch Space" class={`tp-menu wb-thick wb-spaces-menu${shown ? ' shown' : ''}`}
      style={{ left, bottom: innerHeight - anchor.y + MENU.gap, transformOrigin: origin, '--m-in': `${MENU.in}ms`, '--m-out': `${MENU.out}ms`, '--m-from': MENU.from, '--m-blur': `${MENU.blur}px` }}
      onKeyDown={e => { const run = KEYS[e.key]; if (!run) return; if (e.key !== 'Tab') e.preventDefault(); run(); }}
      onPointerLeave={() => setHl(h => ({ ...h, i: -1 }))}
      onTransitionEnd={e => { if (e.target === e.currentTarget && e.propertyName === 'transform') onDone(); }}>
      <div class="wb-spaces-menu-list" style={{ maxHeight: CMD.rows * ROW }}>
        <span class={lit(hl.i >= 0 && hl.i < sticky)} aria-hidden="true" style={{ transform: `translateY(${clamp(hl.i, 0, sticky - 1) * ROW}px)` }} />
        {s.spaces.map((sp, i) => <button key={sp.id} role="menuitemradio" aria-checked={i === s.space} class="tp-mrow" tabIndex={-1}
          style={{ ...delay(i), '--tp-accent': sp.accent }} onPointerEnter={() => light(i)} onClick={() => pick(i)}>
          <span class="st-mcheck">{i === s.space && <Icon name="check" size={15} />}</span>
          <SpaceGlyph icon={sp.icon} size={16} /><span class="wb-spaces-menu-name">{sp.name}</span>
        </button>)}
      </div>
      <div class="wb-mrule" aria-hidden="true" style={delay(s.spaces.length)} />
      <div class="wb-spaces-menu-sticky">
        <span class={lit(hl.i === sticky)} aria-hidden="true" />
        <button role="menuitem" class="tp-mrow" tabIndex={-1} style={delay(Math.min(s.spaces.length, CMD.rows) + 1)}
          onPointerEnter={() => light(sticky)} onClick={() => pick(sticky)}>
          <span class="st-mcheck" /><Icon name="plus" size={16} /><span class="wb-spaces-menu-name">New Space</span>
        </button>
      </div>
    </div>
  </div>;
}
