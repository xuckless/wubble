// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The extensions popover in TOP, opened from the sidebar's extensions button: ported from wubble 0.6.6 (tag v0.6.6,
// crates/wubble-ui/ui/components/extensions-popover.slint, the owner's own: a row per extension, its action's icon,
// title and badge, then "Manage extensions"), with each row's pin, as Chrome's extensions menu has it: the pinned ones
// come first (the sidebar shows none: owner, 2026-12-09). The design has no extensions: the panel is the Spaces popup's (./spaces-menu.tsx, the touch kit's
// Menu), opening above the button. Every action, pinned or not, is Chrome's (./extensions.tsx `actions`); a click runs
// it as its toolbar button would, its popup hanging from the extensions button; the pin is Chrome's
// (extensions.pin); Manage opens Settings' Extensions section. Its life is the store's (Surface::Extensions, driven
// by ../overlay.tsx), as the Spaces popup's: it enters, reports its panel (`onDone`), leaves when the host says
// closing, then says so; a press outside the panel or Escape closes it.
import type { RefObject } from 'preact';
import { useEffect, useLayoutEffect, useState } from 'preact/hooks';
import { request } from '../bridge';
import { clamp } from '../core/physics';
import { size, space as gaps } from '../core/tokens';
import { MENU } from '../pages/touch-kit';
import { actions } from './extensions';
import { Icon } from './icons';
import type { Rect } from './spaces-menu';

/** `.tp-menu`'s width. */
const WIDTH = 260;

export function ExtensionsPopover({ anchor, leaving, panel, onDone }: {
  anchor: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  // in after two frames, so the panel is drawn small before it grows (the design's usePresence)
  const [entered, setEntered] = useState(false);
  useLayoutEffect(() => {
    let r2 = 0;
    const r1 = requestAnimationFrame(() => { r2 = requestAnimationFrame(() => setEntered(true)); });
    return () => { cancelAnimationFrame(r1); cancelAnimationFrame(r2); };
  }, []);
  useEffect(() => { panel.current?.focus(); }, []);
  const shown = entered && !leaving;

  const close = () => request('overlay.close', { surface: 'Extensions' });
  const run = (id: string) => close().then(() => request('extensions.run', { id, rect: anchor }));
  const manage = () => close().then(() => request('tab.navigate', { url: 'chrome://wubble-settings/#extensions', mode: 'NewTab' }));

  const list = [...actions.value.filter(a => a.pinned), ...actions.value.filter(a => !a.pinned)];
  const left = clamp(anchor.x + anchor.width / 2 - WIDTH / 2, gaps[2], innerWidth - WIDTH - gaps[2]);
  const origin = `${anchor.x + anchor.width / 2 - left}px calc(100% + ${MENU.gap}px)`;
  const delay = (i: number) => ({ transitionDelay: shown ? `${MENU.first + i * MENU.stagger}ms` : '0ms' });
  return <div class="wb-spaces-layer" onPointerDown={e => { if (e.target === e.currentTarget) close(); }}>
    <div ref={panel} tabIndex={-1} role="menu" aria-label="Extensions" class={`tp-menu wb-thick wb-spaces-menu wb-ext-menu${shown ? ' shown' : ''}`}
      style={{ left, width: WIDTH, bottom: innerHeight - anchor.y + MENU.gap, transformOrigin: origin, '--m-in': `${MENU.in}ms`, '--m-out': `${MENU.out}ms`, '--m-from': MENU.from, '--m-blur': `${MENU.blur}px` }}
      onKeyDown={e => { if (e.key === 'Escape') { e.preventDefault(); close(); } }}
      onTransitionEnd={e => { if (e.target === e.currentTarget && e.propertyName === 'transform') onDone(); }}>
      <div class="wb-spaces-menu-list">
        {list.length === 0 && <div class="tp-mrow wb-ext-none" style={delay(0)}>No extensions</div>}
        {list.map((a, i) => <div key={a.id} class="tp-mrow wb-ext-row" style={delay(i)}>
          <button role="menuitem" class={`wb-ext-run${a.enabled ? '' : ' wb-ext-off'}`} title={a.title || a.name} onClick={() => run(a.id)}>
            <span class="wb-ext wb-ext-icon">
              {a.icon ? <img src={a.icon} width={size.icon} height={size.icon} alt="" /> : <Icon name="puzzle" />}
              {/* the badge Chrome draws on the icon, at its lower right */}
              {a.badge && <span class="wb-ext-badge" style={{ color: a.badgeColor || undefined, background: a.badgeBackground || undefined }}>{a.badge}</span>}
            </span><span class="wb-spaces-menu-name">{a.name}</span>
          </button>
          <button class={`wb-ib wb-press${a.pinned ? ' wb-ib-on' : ''}`} aria-pressed={a.pinned} aria-label={`${a.pinned ? 'Unpin' : 'Pin'} ${a.name}`}
            title={a.pinned ? 'Unpin' : 'Pin to the top'} onClick={() => request('extensions.pin', { id: a.id, pinned: !a.pinned })}>
            <Icon name="pin" size={15} />
          </button>
        </div>)}
      </div>
      <div class="wb-mrule" aria-hidden="true" style={delay(list.length)} />
      <div class="wb-spaces-menu-sticky">
        <button role="menuitem" class="tp-mrow" style={delay(list.length + 1)} onClick={manage}>
          <span class="st-mcheck" /><Icon name="settings" size={16} /><span class="wb-spaces-menu-name">Manage extensions</span>
        </button>
      </div>
    </div>
  </div>;
}
