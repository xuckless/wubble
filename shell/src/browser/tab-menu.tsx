// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The tab menu (right-click a tab), ported 1:1 from the design (xuckless/the-wallpaper-project, pixl-playroom,
// src/wubble/browser/tabmenu.tsx, `@source tab-menu`; its CSS is `@source menu-css`, in tab-menu.css): thick glass that
// grows out of the pointer, rows 30 ms apart, leaves back into it. Driven by the rows of `wubble-core`'s `tabmenu`
// (`entries`: label, icon, danger, run; the store's Menu); a Separator row (no label) draws the divider.
// Differs from the design: it does not own whether it is shown. The store does (the Menu surface, overlay.tsx): it
// shows the menu while `leaving` is false and answers `onDone` after each animation (in: its panel is reported; out:
// it is gone); a chosen row is reported by its index (`onPick`, MenuPick) and the store closes the menu (`leaving`).
import { useLayoutEffect, useState } from 'preact/hooks';
import { motion, popover } from '../core/tokens';
import { Icon } from './icons';
import type { Menu } from './model';
import '../pages/touch.css';
import './tab-menu.css';

export function TabMenu({ at, items, root, panel: el, leaving, onPick, onDismiss, onDone }: {
  at: { x: number; y: number }; items: Menu['entries']; root: { current: HTMLElement | null }; panel: { current: HTMLDivElement | null };
  leaving: boolean; onPick(index: number): void; onDismiss(): void; onDone(): void;
}) {
  const [pos, setPos] = useState<{ x: number; y: number; ox: number; oy: number } | null>(null);

  useLayoutEffect(() => {
    // keep it inside the window, all its rows shown (a menu never scrolls but in a window too short for it); it still
    // grows out of the point that was clicked
    const r = root.current!.getBoundingClientRect(), m = el.current!, gap = popover.gap;
    const x = Math.min(at.x - r.left, r.width - m.offsetWidth - gap), y = Math.max(gap, Math.min(at.y - r.top, r.height - m.offsetHeight - gap));
    setPos({ x, y, ox: at.x - r.left - x, oy: at.y - r.top - y });
    m.querySelector<HTMLElement>('button:not(:disabled)')?.focus({ preventScroll: true });
  }, [at.x, at.y]);
  useLayoutEffect(() => {
    const away = (e: PointerEvent) => { if (!el.current?.contains(e.target as Node)) onDismiss(); };
    addEventListener('pointerdown', away, true);
    return () => removeEventListener('pointerdown', away, true);
  }, [onDismiss]);

  const key = (e: KeyboardEvent) => {
    if (e.key === 'Escape') { e.preventDefault(); onDismiss(); return; }
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    const rows = [...el.current!.querySelectorAll<HTMLElement>('button:not(:disabled)')];
    const i = rows.indexOf(document.activeElement as HTMLElement);
    rows[(i + (e.key === 'ArrowDown' ? 1 : -1) + rows.length) % rows.length]?.focus();
  };

  let n = 0;
  return <div ref={el} class={`wb-menu wb-thick wb-glass${leaving ? ' wb-menu-out' : ''}`} role="menu" aria-label="Tab" onKeyDown={key}
    onContextMenu={e => e.preventDefault()} onAnimationEnd={e => { if (e.target === e.currentTarget) onDone(); }}
    style={{ left: `${pos?.x ?? 0}px`, top: `${pos?.y ?? 0}px`, transformOrigin: pos ? `${pos.ox}px ${pos.oy}px` : undefined, visibility: pos ? undefined : 'hidden' }}>
    {items.map((it, i) => it.label === ''
      ? <div key={`rule${i}`} class="wb-mrule on" role="separator" />
      : <button key={`${i}${it.label}`} role="menuitem" class={`wb-menu-row wb-press${it.danger ? ' wb-menu-danger' : ''}`}
        style={{ animationDelay: `${40 + n++ * motion.overlap.stagger}ms` }} onClick={() => onPick(i)}>
        <Icon name={it.icon} /><span>{it.label}</span>
      </button>)}
  </div>;
}
