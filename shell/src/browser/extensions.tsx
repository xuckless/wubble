// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The extensions strip. The design has no place for extensions, so they sit in the sidebar's bottom bar beside
// Settings, as Arc puts them: the pinned actions as the design's icon buttons, then the extensions button, which opens
// the extensions popover in TOP (every action with its pin: ./extensions-popover.tsx, a store surface; Chrome's own
// extensions menu stays on the Settings button's secondary click). Everything is Chrome's (the host's ExtensionsStrip: the toolbar's own model):
// icon, badge text and colours, title, enabled on this page; the list comes as the host's `extensions` event. A click
// runs the action as its toolbar button would: its popup hangs from the button, and follows it while the sidebar
// moves or the window resizes (follow(), from the window's layout loop).
import { signal } from '@preact/signals';
import { box, on, request } from '../bridge';
import { Icon } from './icons';

/** One action as the host sends it; colours are CSS, empty for the default. */
export interface Action {
  id: string; name: string; title: string; icon: string; badge: string; badgeColor: string; badgeBackground: string;
  enabled: boolean; pinned: boolean;
}

/** The window's actions, as the host last sent them (BOTTOM's strip and TOP's popover each keep the list). */
export const actions = signal<Action[]>([]);
on<Action[]>('extensions', list => { actions.value = list; });
request<Action[]>('extensions.list').then(list => { actions.value = list; }, () => {});

/** The button a popup or the menu last opened from (it dies with the gesture's bubble), and its box as last told. */
let anchor: Element | null = null, told = '';

/** Tells the host where the anchor button is now, when it moved. */
export function follow() {
  if (!anchor?.isConnected) return;
  const rect = box(anchor), key = JSON.stringify(rect);
  if (key !== told) { told = key; request('extensions.anchor', rect); }
}

/** Runs `op` from `button` (the bubble it opens hangs from it), with its box as `rect` and `anchor`. */
function from(button: Element, op: string, args: object = {}) {
  anchor = button;
  const rect = box(button);
  told = JSON.stringify(rect);
  return request(op, { ...args, ...rect, anchor: rect.rect });
}

/** The badge Chrome draws on an action's icon, at its lower right. */
export function ActionIcon({ action: a }: { action: Action }) {
  return <>
    {a.icon ? <img src={a.icon} width={16} height={16} alt="" /> : <Icon name="puzzle" />}
    {a.badge && <span class="wb-ext-badge" style={{ color: a.badgeColor || undefined, background: a.badgeBackground || undefined }}>{a.badge}</span>}
  </>;
}

export function Extensions({ vertical, open }: { vertical: boolean; open: boolean }) {
  const all = actions.value;
  if (!all.length) return null;
  return <div class={`wb-exts${vertical ? ' wb-exts-v' : ''}`} aria-label="Extensions">
    {all.filter(a => a.pinned).map(a => <button key={a.id} class={`wb-ib wb-press wb-ext${a.enabled ? '' : ' wb-ext-off'}`}
      aria-label={a.title || a.name} title={a.title || a.name} onClick={e => from(e.currentTarget, 'extensions.run', { id: a.id })}>
      <ActionIcon action={a} />
    </button>)}
    {/* the popover runs an action from here: its popup hangs from this button */}
    <button class={`wb-ib wb-press${open ? ' wb-ib-on' : ''}`} aria-label="Extensions" title="Extensions" aria-expanded={open}
      onClick={e => open ? request('overlay.close', { surface: 'Extensions' }) : from(e.currentTarget, 'overlay.open', { surface: 'Extensions' })}><Icon name="puzzle" /></button>
  </div>;
}
