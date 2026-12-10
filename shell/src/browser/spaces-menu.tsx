// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The Spaces popup in TOP, ported from wubble 0.6.6 (crates/wubble-ui/ui/kit/chrome/spaces-menu.slint SpacesMenu, its
// wiring in ui/app.slint and ui/components/sidebar.slint; owner, 2026-11-19: the "^" "opens up popup with all the saved
// spaces ... and a sticky new session inside that popup"). The design has no Spaces menu: it is the one popover
// (./popover.tsx: placed, entering and leaving as every popover does, over the switcher's box `anchor`), growing from
// the "^"'s centre, with the settings Select's check column (pages/settings.tsx Select). Its lines: every Space in
// order, its icon then its name, the current one checked in its own colour; past the popover's height they scroll.
// Under them, after the menu's rule, the sticky New Space row. One highlight follows the pointer and the keys (Up/Down
// wrap over both parts, Enter or Space picks, Escape and Tab close). A pick is the store's (ActivateSpace,
// CreateSpace), then the popup closes through it.
// A row dragged out of the sidebar (tab-drag.tsx) opens it after a rest on the switcher: BOTTOM holds the pointer, so
// the line under it is found here from the store's pointer, lit, and told to the store (tabs.drag {Popup}), whose drop
// moves the row there (0.6.6's tabdrag.rs).
// Left out: 0.6.6's dustbin on an agent Space's row (the store has no shell action that deletes a Space), the design's
// scroll thumb (the list scrolls natively), and following a window resize while open.
import type { RefObject } from 'preact';
import { useEffect, useState } from 'preact/hooks';
import { request } from '../bridge';
import { clamp } from '../core/physics';
import { popover } from '../core/tokens';
import { CMD } from './command';
import { Icon } from './icons';
import { act, type Store } from './model';
import { Popover, type Rect } from './popover';
import { SpaceGlyph } from './tabs';
import type { OnPopup } from './tab-drag';

export function SpacesMenu({ store, anchor, leaving, panel, onDone }: {
  store: Store; anchor: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const s = store.state.value;
  const [hl, setHl] = useState({ i: -1, jump: true });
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
  /** The kit menu's keys (Escape is the popover's); Tab closes and goes on. */
  const KEYS: Record<string, () => unknown> = {
    ArrowDown: () => go(1), ArrowUp: () => go(-1), Enter: () => hl.i >= 0 && pick(hl.i), ' ': () => hl.i >= 0 && pick(hl.i), Tab: close,
  };
  // grows from the "^": the switcher's last tile, after the current Space's (beside it, or under it on the rail)
  const tile = anchor.width > anchor.height ? anchor.height : anchor.width;
  const from = { x: anchor.x + anchor.width - tile / 2, y: anchor.y + anchor.height - tile / 2 };
  const lit = (on: boolean) => `tp-menu-hl${on ? ' on' : ''}${hl.jump ? ' jump' : ''}`;
  // a dragged row over the popup: the line under the store's pointer
  const d = s.drag, at = d && d.popup !== 'Closed' ? d.at : null;
  useEffect(() => {
    const list = panel.current;
    if (!d || !at || !list) return;
    const el = document.elementFromPoint(at.x, at.y);
    const row = el?.closest('.tp-mrow');
    const i = row ? [...list.querySelectorAll('.tp-mrow')].indexOf(row) : -1;
    const on: OnPopup | null = i < 0 ? (el && list.contains(el) ? 'Panel' : null) : i < sticky ? { Space: s.spaces[i].id } : 'NewSpace';
    setHl(h => h.i === i ? h : { i, jump: h.i < 0 });
    if (JSON.stringify(on) !== JSON.stringify(d.on)) request('tabs.drag', { input: { Popup: { on } } });
  }, [at?.x, at?.y]);
  return <Popover surface="Spaces" label="Switch Space" anchor={anchor} from={from} leaving={leaving} panel={panel} onDone={onDone}
    onKeyDown={e => { const run = KEYS[e.key]; if (!run) return; if (e.key !== 'Tab') e.preventDefault(); run(); }}
    onPointerLeave={() => setHl(h => ({ ...h, i: -1 }))}>
    {delay => <>
      <div class="wb-pop-list">
        <span class={lit(hl.i >= 0 && hl.i < sticky)} aria-hidden="true" style={{ transform: `translateY(${clamp(hl.i, 0, sticky - 1) * popover.row}px)` }} />
        {s.spaces.map((sp, i) => <button key={sp.id} role="menuitemradio" aria-checked={i === s.space} class="tp-mrow" tabIndex={-1}
          style={{ ...delay(i), '--tp-accent': sp.accent }} onPointerEnter={() => light(i)} onClick={() => pick(i)}>
          <span class="st-mcheck">{i === s.space && <Icon name="check" />}</span>
          <SpaceGlyph icon={sp.icon} /><span class="wb-pop-name">{sp.name}</span>
        </button>)}
      </div>
      <div class="wb-mrule" aria-hidden="true" style={delay(s.spaces.length)} />
      <div class="wb-pop-sticky">
        <span class={lit(hl.i === sticky)} aria-hidden="true" />
        <button role="menuitem" class="tp-mrow" tabIndex={-1} style={delay(Math.min(s.spaces.length, CMD.rows) + 1)}
          onPointerEnter={() => light(sticky)} onClick={() => pick(sticky)}>
          <span class="st-mcheck" /><Icon name="plus" /><span class="wb-pop-name">New Space</span>
        </button>
      </div>
    </>}
  </Popover>;
}
