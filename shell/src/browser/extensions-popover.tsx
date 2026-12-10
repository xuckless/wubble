// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The extensions popover in TOP, opened from the sidebar's extensions button: ported from wubble 0.6.6 (tag v0.6.6,
// crates/wubble-ui/ui/components/extensions-popover.slint, the owner's own: a row per extension, its action's icon,
// title and badge, then "Manage extensions"), with each row's pin, as Chrome's extensions menu has it: the pinned ones
// come first (the sidebar shows none: owner, 2026-12-09). The design has no extensions: the panel is the one popover
// (./popover.tsx), above the button. Every action, pinned or not, is Chrome's (./extensions.tsx `actions`); a click runs
// it as its toolbar button would, its popup hanging from the extensions button; the pin is Chrome's (extensions.pin);
// Manage opens Settings' Extensions section. A right-click on a row shows Chrome's menu of the extension, as its row in
// Chrome's extensions menu has it (extensions.menu), over the popover. Its life is the store's (Surface::Extensions), as
// every popover's.
import type { RefObject } from 'preact';
import { useRef } from 'preact/hooks';
import { request } from '../bridge';
import { size } from '../core/tokens';
import { actions } from './extensions';
import { Icon } from './icons';
import { Popover, type Rect } from './popover';
import { tipOf } from './notices';

export function ExtensionsPopover({ anchor, leaving, panel, onDone }: {
  anchor: Rect; leaving: boolean; panel: RefObject<HTMLDivElement>; onDone(): void;
}) {
  const close = () => request('overlay.close', { surface: 'Extensions' });
  // the popup opens once the popover has gone: the page taking the focus back as it goes would close it
  const later = useRef<string>();
  const run = (id: string) => { later.current = id; close(); };
  const manage = () => close().then(() => request('tab.navigate', { url: 'chrome://wubble-settings/#extensions', mode: 'NewTab' }));
  const list = [...actions.value.filter(a => a.pinned), ...actions.value.filter(a => !a.pinned)];
  const done = () => { onDone(); if (leaving && later.current) request('extensions.run', { id: later.current, rect: anchor }); };
  return <Popover surface="Extensions" label="Extensions" anchor={anchor} leaving={leaving} panel={panel} onDone={done}>
    {delay => <>
      <div class="wb-pop-list">
        {list.length === 0 && <div class="tp-mrow wb-ext-none" style={delay(0)}>No extensions</div>}
        {list.map((a, i) => <div key={a.id} class="tp-mrow wb-ext-row" style={delay(i)}
          onContextMenu={e => { e.preventDefault(); request('extensions.menu', { id: a.id, x: e.clientX, y: e.clientY }); }}>
          <button role="menuitem" class={`wb-ext-run${a.enabled ? '' : ' wb-ext-off'}`} {...tipOf(a.title || a.name)} onClick={() => run(a.id)}>
            <span class="wb-ext wb-ext-icon">
              {a.icon ? <img src={a.icon} width={size.icon} height={size.icon} alt="" /> : <Icon name="puzzle" />}
              {/* the badge Chrome draws on the icon, at its lower right */}
              {a.badge && <span class="wb-ext-badge" style={{ color: a.badgeColor || undefined, background: a.badgeBackground || undefined }}>{a.badge}</span>}
            </span><span class="wb-pop-name">{a.name}</span>
          </button>
          <button class={`wb-ib wb-press${a.pinned ? ' wb-ib-on' : ''}`} aria-pressed={a.pinned} aria-label={`${a.pinned ? 'Unpin' : 'Pin'} ${a.name}`}
            {...tipOf(a.pinned ? 'Unpin' : 'Pin to the top')} onClick={() => request('extensions.pin', { id: a.id, pinned: !a.pinned })}>
            <Icon name="pin" size="sm" />
          </button>
        </div>)}
      </div>
      <div class="wb-mrule" aria-hidden="true" style={delay(list.length)} />
      <div class="wb-pop-sticky">
        <button role="menuitem" class="tp-mrow" style={delay(list.length + 1)} onClick={manage}>
          <span class="st-mcheck" /><Icon name="settings" /><span class="wb-pop-name">Manage extensions</span>
        </button>
      </div>
    </>}
  </Popover>;
}
