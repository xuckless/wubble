// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The extensions button. The design has no place for extensions, so the button sits in the sidebar's bottom bar
// beside Settings, as Arc puts it, and the extensions live in its popover in TOP (every action, the pinned ones first,
// with its pin: ./extensions-popover.tsx, a store surface; owner, 2026-12-09: none in the sidebar itself; Chrome's own
// extensions menu stays on the Settings button's secondary click). Everything is Chrome's (the host's ExtensionsStrip:
// the toolbar's own model): icon, badge text and colours, title, enabled on this page; the list comes as the host's
// `extensions` event. An action run from the popover opens its popup hanging from this button, which follows it while
// the sidebar moves or the window resizes (follow(), from the window's layout loop).
import { signal } from '@preact/signals';
import { box, on, request } from '../bridge';
import { Icon } from './icons';
import { tipOf } from './notices';

/** One action as the host sends it; colours are CSS, empty for the default. */
export interface Action {
  id: string; name: string; title: string; icon: string; badge: string; badgeColor: string; badgeBackground: string;
  enabled: boolean; pinned: boolean;
}

/** The window's actions, as the host last sent them (BOTTOM's button and TOP's popover each keep the list). */
export const actions = signal<Action[]>([]);
on<Action[]>('extensions', list => { actions.value = list; });
request<Action[]>('extensions.list').then(list => { actions.value = list; }, () => {});

/** The extensions button while it is on screen (an action's popup hangs from it), and its box as last told. */
let anchor: Element | null = null, told = '';

/** Tells the host where the anchor button is now, when it moved. */
export function follow() {
  // the button went (the sidebar hid, the list emptied): the host's popups hang from the page's corner instead
  if (!anchor?.isConnected) { if (told) { told = ''; request('extensions.anchor', {}); } return; }
  const rect = box(anchor), key = JSON.stringify(rect);
  if (key !== told) { told = key; request('extensions.anchor', rect); }
}


/** The extensions button: opens the popover (or closes it while open); the popover's actions run from here. */
export function Extensions({ open }: { open: boolean }) {
  if (!actions.value.length) return null;
  return <button ref={el => { anchor = el; }} class={`wb-ib wb-press${open ? ' wb-ib-on' : ''}`} aria-label="Extensions" {...tipOf('Extensions')} aria-expanded={open}
    onClick={e => {
      if (open) return request('overlay.close', { surface: 'Extensions' });
      const rect = box(e.currentTarget);
      told = JSON.stringify(rect);
      return request('overlay.open', { surface: 'Extensions', ...rect, anchor: rect.rect });
    }}><Icon name="puzzle" /></button>;
}
