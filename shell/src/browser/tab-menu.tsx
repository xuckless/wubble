// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The context menu: the tab menu (right-click a tab), ported 1:1 from the design (xuckless/the-wallpaper-project,
// pixl-playroom, src/wubble/browser/tabmenu.tsx, `@source tab-menu`; its CSS is `@source menu-css`, in tab-menu.css):
// thick glass that grows out of the pointer, rows 30 ms apart, leaves back into it. Driven by the store's Menu (wubble-core
// tabmenu.rs: label, icon, danger, run; a Separator row, no label, draws the divider). The same menu draws Chrome's
// context menus (a page's, a field's in wubble's own UI: Target::Chrome, //wubble/menus.cc), as wubble 0.6.6 drew the
// page's with its kit menu (tag v0.6.6, crates/wubble-ui/ui/kit/controls/menu.slint PointMenu, wubble-core
// controls/menu.rs): greyed rows, a check on a checked one, an extension's picture as its icon, a key's text (`key`),
// and submenus, each a panel beside its row (0.6.6 drew none: derived, as Chrome's menus open them).
// 0.6.6's look and keys: ONE highlight per panel glides between rows following the pointer and the focus, and appears in
// place when it arrives while none was lit; a pointer open lights nothing; Down/Up move with wrap over the rows (greyed
// ones take the focus but are never lit or chosen), Enter or Space choose, Right opens a submenu and Left closes it,
// Escape and Tab close; no type-ahead, Home/End or mnemonic.
// Differs from the design: it does not own whether it is shown. The store does (the Menu surface, overlay.tsx): it
// shows the menu while `leaving` is false and answers `onIn` once each panel is in (with every panel), `onDone` once it
// is gone; a chosen row is reported by its index (`onPick`, MenuPick) and the store closes the menu; which submenus show
// is the store's too (`open`, asked for with `onSub`, MenuSub). A pick or a dismissal gives the focus back to what had
// it (a field of the command bar, whose Cut or Paste the host then runs).
import type { ComponentChildren } from 'preact';
import { useLayoutEffect, useState } from 'preact/hooks';
import { clamp } from '../core/physics';
import { motion, popover, size } from '../core/tokens';
import { Icon } from './icons';
import type { Menu } from './model';
import '../pages/touch.css';
import './tab-menu.css';

type Entry = Menu['entries'][number];
/** Where a panel sits in the window and the point it grows out of, in it. */
interface Place { x: number; y: number; ox: number; oy: number }
/** A panel's lit row (its index in the menu, -1 none), the row's top in the panel, and whether it appears in place. */
interface Lit { i: number; top: number; jump: boolean }
const OFF: Lit = { i: -1, top: 0, jump: true };

export function TabMenu({ at, items, open = [], root, panel: el, leaving, onPick, onSub, onDismiss, onIn, onDone }: {
  at: { x: number; y: number }; items: Menu['entries']; open?: number[]; root: { current: HTMLElement | null };
  panel: { current: HTMLDivElement | null }; leaving: boolean;
  onPick(index: number): void; onSub(open: number[]): void; onDismiss(): void; onIn(panels: HTMLElement[]): void; onDone(): void;
}) {
  // what had the focus before the menu took it
  const [before] = useState(() => document.activeElement as HTMLElement | null);
  const [lit, setLit] = useState<Lit[]>([]);
  // a submenu opened by Right takes the focus to its first row; one opened by the pointer does not
  const [byKey, setByKey] = useState(false);
  const panels = () => [...(el.current?.parentElement?.querySelectorAll<HTMLElement>(':scope > .wb-menu') ?? [])];
  const panelOf = (node: Node | null) => panels().findIndex(p => p.contains(node));
  const back = () => { if (before && before !== document.body) before.focus({ preventScroll: true }); };
  const dismiss = () => { back(); onDismiss(); };
  const levels: (number | null)[] = [null, ...open];
  const rowsOf = (parent: number | null) => items.flatMap((it, i) => (it.parent ?? null) === parent ? [i] : []);
  const light = (k: number, i: number, row: HTMLElement) => setLit(l => {
    const next = [...l];
    next[k] = items[i].disabled ? OFF : { i, top: row.offsetTop, jump: (l[k]?.i ?? -1) < 0 };
    return next;
  });
  /** The pointer on row `i` of panel `k`: its submenu shows (only it), or none past this panel. */
  const hover = (k: number, i: number, row: HTMLElement) => {
    light(k, i, row);
    const sub = items[i].run === 'Sub' && !items[i].disabled ? [...open.slice(0, k), i] : open.slice(0, k);
    if (sub.join() !== open.join()) { setByKey(false); onSub(sub); }
  };
  const choose = (k: number, i: number) => {
    const it = items[i];
    if (it.disabled) return;
    if (it.run === 'Sub') { onSub([...open.slice(0, k), i]); return; }
    back();
    onPick(i);
  };

  useLayoutEffect(() => {
    const away = (e: PointerEvent) => { if (panelOf(e.target as Node) < 0) dismiss(); };
    addEventListener('pointerdown', away, true);
    return () => removeEventListener('pointerdown', away, true);
  }, [onDismiss]);
  // a submenu that closed takes its highlight along, and its glass: the panels placed are reported again (one coming in
  // is reported once in, onIn)
  useLayoutEffect(() => {
    setLit(l => l.slice(0, open.length + 1));
    if (!leaving) onIn(panels().filter(p => p.style.visibility !== 'hidden'));
  }, [open.join()]);

  const key = (e: KeyboardEvent) => {
    const k = Math.max(0, panelOf(document.activeElement));
    const rows = [...(panels()[k]?.querySelectorAll<HTMLElement>('.wb-menu-row') ?? [])];
    const at = rows.indexOf(document.activeElement as HTMLElement);
    const row = rows[at], i = row ? Number(row.dataset.i) : -1;
    const step = (d: 1 | -1) => rows[at < 0 ? (d > 0 ? 0 : rows.length - 1) : (at + d + rows.length) % rows.length]?.focus();
    const KEYS: Record<string, () => unknown> = {
      ArrowDown: () => step(1), ArrowUp: () => step(-1),
      ArrowRight: () => { if (i >= 0 && items[i].run === 'Sub' && !items[i].disabled) { setByKey(true); onSub([...open.slice(0, k), i]); } },
      ArrowLeft: () => {
        if (k === 0) return;
        onSub(open.slice(0, k - 1));
        panels()[k - 1]?.querySelector<HTMLElement>(`[data-i="${open[k - 1]}"]`)?.focus();
      },
      Enter: () => i >= 0 && choose(k, i), ' ': () => i >= 0 && choose(k, i), Escape: dismiss, Tab: dismiss,
    };
    const run = KEYS[e.key];
    if (!run) return;
    e.preventDefault();
    run();
  };

  /** The menu at the pointer, inside the window, all its rows shown (a menu never scrolls but in a window too short for
   *  it); it still grows out of the point that was clicked. */
  const atPointer = (m: HTMLElement): Place => {
    const r = root.current!.getBoundingClientRect(), gap = popover.gap;
    const x = clamp(at.x - r.left, gap, r.width - m.offsetWidth - gap), y = clamp(at.y - r.top, gap, r.height - m.offsetHeight - gap);
    return { x, y, ox: at.x - r.left - x, oy: at.y - r.top - y };
  };
  /** A submenu beside its row in panel `k - 1`: on its right, or its left where the window ends; its first row level
   *  with the row; it grows out of the row's edge. */
  const besideRow = (k: number) => (m: HTMLElement): Place => {
    const r = root.current!.getBoundingClientRect(), gap = popover.gap, pad = popover.pad;
    const parent = panels()[k - 1]!.getBoundingClientRect();
    const row = panels()[k - 1]!.querySelector(`[data-i="${open[k - 1]}"]`)!.getBoundingClientRect();
    const right = parent.right - r.left - pad + m.offsetWidth <= r.width - gap;
    const x = right ? parent.right - r.left - pad : parent.left - r.left + pad - m.offsetWidth;
    const y = clamp(row.top - r.top - pad, gap, r.height - m.offsetHeight - gap);
    return { x, y, ox: right ? 0 : m.offsetWidth, oy: row.top - r.top - y + row.height / 2 };
  };

  return <>{levels.map((parent, k) => {
    const rows = rowsOf(parent);
    const icons = rows.some(i => items[i].icon);
    const hl = lit[k] ?? OFF;
    let n = 0;
    return <Panel key={parent ?? 'menu'} outer={k === 0 ? el : undefined} place={k === 0 ? atPointer : besideRow(k)} leaving={leaving}
      focus={k === 0 || byKey} onKeyDown={key} onPointerLeave={() => setLit(l => Object.assign([...l], { [k]: open[k] === hl.i ? hl : OFF }))}
      onIn={() => onIn(panels())} onOut={k === 0 ? onDone : undefined}>
      <span class={`tp-menu-hl${hl.i >= 0 ? ' on' : ''}${hl.jump ? ' jump' : ''}${hl.i >= 0 && items[hl.i].danger ? ' danger' : ''}`}
        aria-hidden="true" style={{ transform: `translateY(${hl.top - popover.pad}px)` }} />
      {rows.map(i => {
        const it = items[i], sub = it.run === 'Sub';
        return it.run === 'Separator'
          ? <div key={`rule${i}`} class="wb-mrule on" role="separator" />
          : <button key={`${i}${it.label}`} data-i={i} tabIndex={-1} role="menuitem" aria-haspopup={sub || undefined}
            aria-expanded={sub ? open[k] === i : undefined} aria-disabled={it.disabled || undefined}
            class={`wb-menu-row wb-press${it.danger ? ' wb-menu-danger' : ''}`} style={{ animationDelay: `${40 + n++ * motion.overlap.stagger}ms` }}
            onPointerEnter={e => hover(k, i, e.currentTarget)} onFocus={e => light(k, i, e.currentTarget)} onClick={() => choose(k, i)}>
            {icons && <RowIcon icon={it.icon} />}<span>{it.label}</span>
            {it.key && <kbd>{it.key}</kbd>}{sub && <Icon name="chevronRight" size="sm" class="tp-mrow-sub" />}
          </button>;
      })}
    </Panel>;
  })}</>;
}

/** A row's icon: a glyph by name, an extension's picture (the host's data: URL), or the empty column every label of
 *  the panel starts after. */
function RowIcon({ icon }: { icon: string }) {
  if (icon.startsWith('data:image/')) return <img class="wb-menu-pic" src={icon} width={size.icon} height={size.icon} alt="" />;
  return icon ? <Icon name={icon} /> : <span class="wb-menu-pic" />;
}

/** One panel of the menu: placed once drawn (`place`), focused when `focus` (the menu's own panel, which lights nothing;
 *  a submenu opened by key: its first row), entering and leaving as the tab menu does; the menu's own is `outer`. */
function Panel({ outer: el, place, leaving, focus, onKeyDown, onPointerLeave, onIn, onOut, children }: {
  outer?: { current: HTMLDivElement | null }; place(m: HTMLElement): Place; leaving: boolean; focus: boolean;
  onKeyDown(e: KeyboardEvent): void; onPointerLeave(): void; onIn(): void; onOut?(): void; children: ComponentChildren;
}) {
  const [pos, setPos] = useState<Place | null>(null);
  const [mine] = useState<{ current: HTMLDivElement | null }>({ current: null });
  useLayoutEffect(() => {
    const m = mine.current!;
    setPos(place(m));
    if (!focus) return;
    const first = m.querySelector<HTMLElement>('.wb-menu-row:not([aria-disabled])');
    (el ? m : first ?? m).focus({ preventScroll: true });
  }, []);
  return <div ref={m => { mine.current = m; if (el) el.current = m; }} tabIndex={-1} role="menu"
    class={`wb-menu wb-thick wb-glass${leaving ? ' wb-menu-out' : ''}`} onKeyDown={onKeyDown} onPointerLeave={onPointerLeave}
    onContextMenu={e => e.preventDefault()} onAnimationEnd={e => { if (e.target === e.currentTarget) (leaving ? onOut?.() : onIn()); }}
    style={{ left: `${pos?.x ?? 0}px`, top: `${pos?.y ?? 0}px`, transformOrigin: pos ? `${pos.ox}px ${pos.oy}px` : undefined, visibility: pos ? undefined : 'hidden' }}>
    {children}
  </div>;
}
