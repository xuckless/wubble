// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/tabs.tsx. Part of wubble, GPL-3.0-only.
//
// Changed: a row is a store row (model.ts Item): a pinned row, a folder (its rows under it while open) or an unpinned
// row, one list, so a drag across the pinned rule pins or unpins and a drop under an open folder files a row in it
// (the store's Move). A row's icon is its tab's favicon (Favicon). A closing row stays out of the list until the store
// drops it or unloads it (a pinned row stays, without its tab). A right-click opens the row's or folder's menu
// (onMenu: the store's Menu surface); a row's marks (model.ts Marks) as 0.6.6 drew them (tab-marks.css), a press on
// its sound mark mutes or unmutes it (onMute); a folder the store renames (`renaming`) shows its name in a field.
// The tab peek (onHover) reports the pointer to the store (notices.tsx hoverOn), which decides when the peek shows.
// Touch-sized (`touch`, the store's) rows are 43 high.
// A line dragged over another's middle drops onto it (onDropOnto, the store's DropOnto: a row onto a row makes a folder of
// both, anything onto a folder goes in); the line under it rises and tints while it would. Folders as Discord's server
// folders (wubble, owner 2026-12-09): an open folder's lines sit in a tinted rounded strip; on the rail a closed folder
// is a tile of its first four favicons, an open one its glyph; on the extended sidebar a closed folder's row lists its
// tabs' favicons, as many as fit, then +N.
// A row dragged out of the list (`out`, BOTTOM's: tab-drag.tsx) goes on to the store, which decides what its release
// means (a Space, a split, a new window); a release it takes leaves the list as it was.
/**
 * The tab list. Every row sits on its own spring at slot·pitch, so closing, opening and reordering
 * all settle the same way. The active indicator rides the active row's spring; a new selection glides it there from
 * the row it marked on the follow spring, stretching along its travel (volume kept on the cross axis). Dragging a row
 * lifts it 1:1; the others make room. A held active row wears the mark itself (.wb-tab-on.wb-tab-drag), so nothing of
 * it trails behind.
 */
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { K, LIST_CALM, Loop, Stretch, clamp, spring, squashOf, step, type Spring } from '../core/physics';
import { chrome, size, space } from '../core/tokens';
import { Favicon, Icon, SPACE_ICONS } from './icons';
import { PAGE_TITLES, pageOf, type Item, type Space, type Tab } from './model';
import type { DragOut } from './tab-drag';
import '../pages/touch.css';
import './tab-marks.css';
import './folders.css';
import { tipOf } from './notices';

/** A row's title: our pages by the design's names, else the page's, else its address. */
export const titleOf = (tab: Tab | undefined) => {
  const page = tab && pageOf(tab.url);
  return page ? PAGE_TITLES[page] : tab?.title || tab?.url || 'New tab';
};

// @source tabs
const TABS = {
  pitch: chrome.row + chrome.rowGap, // 37: row 34 + gap 3
  touchPitch: chrome.rowTouch + chrome.rowGap, // 46
  railPitch: chrome.railTile + chrome.rowGap,  // 46: the rail's tiles
  lift: 1.025,          // a dragged row grows a little and casts a shadow
  dragStart: 6,         // px before a press becomes a drag
  exitMs: 190,          // closing row leaves 20% faster than rows enter (240)
  onto: 0.25,           // of a pitch either side of a line's middle: a drop there goes onto the line, not beside it
  into: 0.9,            // a dragged line over a line it drops onto shrinks, as going in…
  host: 1.04,           // …and that line grows to take it
  tile: 4,              // favicons on a closed folder's rail tile (2×2)
} as const;
/** A closed folder's favicons on the extended sidebar: their size and gap, px. */
const FACE = { size: size.iconSm, gap: space[2] } as const;

interface RowAnim { y: Spring; s: Spring; el: HTMLElement | null }

/** A line's key: rows and folders have ids of their own kind. */
const keyOf = (item: Item) => item.kind === 'row' ? `r${item.tab.id}` : `f${item.id}`;

/** The lines under `visible[i]` when it is a folder (the open ones' lines follow it, one level deeper). */
const inside = (visible: Item[], i: number) => {
  const end = visible.findIndex((t, j) => j > i && t.depth <= visible[i].depth);
  return visible.slice(i + 1, end < 0 ? visible.length : end);
};
/** Whether `item` can be dropped onto `target` (the store's DropOnto: rows onto rows, anything onto a folder but itself
 *  or one inside it). */
const takes = (visible: Item[], item: Item, target: Item) => target.kind === 'folder'
  ? target !== item && !(item.kind === 'folder' && inside(visible, visible.indexOf(item)).includes(target))
  : item.kind === 'row';

/** The window's light (chrome.tsx Lights, its data-light) each badge takes the colour of under the pointer, 0.6.6's: the
 *  close light's for close, the middle one's for the sound; the agent's is an indicator, no light. */
const BADGE_LIGHTS = { close: 'close', sound: 'minimize', agent: undefined } as const;

/** A round badge on a row icon's corner, 0.6.6's RailBadge (tag v0.6.6, crates/wubble-ui/ui/kit/chrome/rail-badge.slint,
 *  tab-row.slint, the owner's own): close on the rail tile's top-left while the row is hovered, sound on its top-right,
 *  the agent's on the bottom-right of either layout (tab-marks.css). Without `onPress` it takes no press: the row has it. */
function Badge({ at, icon, label, onPress }: { at: keyof typeof BADGE_LIGHTS; icon: string; label?: string; onPress?(): void }) {
  const cls = `wb-tab-badge wb-tab-badge-${at}`;
  if (!onPress) return <span class={cls} role="img" aria-label={label} {...tipOf(label)}><Icon name={icon} size="xs" /></span>;
  return <button class={cls} data-light={BADGE_LIGHTS[at]} tabIndex={-1} aria-label={label} {...tipOf(label)}
    onClick={e => { e.stopPropagation(); onPress(); }}><Icon name={icon} size="xs" /></button>;
}

/** A closed folder's favicons on the extended sidebar: as many as the row has room for, the last slot "+N" when some
 *  don't fit. */
function FolderFaces({ tabs }: { tabs: Tab[] }) {
  const el = useRef<HTMLSpanElement>(null);
  const [room, setRoom] = useState(0);
  useLayoutEffect(() => {
    const watch = new ResizeObserver(([e]) => setRoom(e.contentRect.width));
    watch.observe(el.current!);
    return () => watch.disconnect();
  }, []);
  const fit = Math.floor((room + FACE.gap) / (FACE.size + FACE.gap));
  const shown = tabs.length > fit ? Math.max(0, fit - 1) : tabs.length;
  return <span class="wb-folder-faces" ref={el} aria-hidden="true">
    {tabs.slice(0, shown).map(t => <Favicon key={t.id} tab={t} size="sm" />)}
    {fit > 0 && shown < tabs.length && <span class="wb-folder-more">+{tabs.length - shown}</span>}
  </span>;
}

export function TabList({ items, active, rail, touch, onPick, onClose, onDrop, onDropOnto, onToggle, onMenu, onMute, onStopAgents, onRename, onHover, renaming, accent, split, out }: {
  /** the rows of the Space's split, marked */
  split?: number[]; items: Item[]; active: number | null; rail: boolean; touch: boolean; accent: string;
  /** the folder whose name is being edited */
  renaming: number | null;
  onPick(row: number): void; onClose(row: number): void; onDrop(item: Item, target: Item, down: boolean): void; onToggle(folder: number): void;
  onDropOnto(item: Item, target: Item): void;
  onMenu(target: { Row: number } | { Folder: number }, at: { x: number; y: number }): void; onMute(tab: Tab): void; onStopAgents(): void; onRename(folder: number, name: string): void;
  /** the pointer is on row `id` (`el`), on none, or pressed (`'press'`: a drag, a pick, a menu take the peek away) */
  onHover?(t: { id: number; el: Element } | null | 'press'): void;
  /** where a row dragged out of the list goes on (BOTTOM's sidebar only) */
  out?: DragOut;
}) {
  // the loop is created once: it reads the pitch through the ref
  const pitchRef = useRef<number>(TABS.pitch);
  pitchRef.current = rail ? TABS.railPitch : touch ? TABS.touchPitch : TABS.pitch;
  const anim = useRef(new Map<string, RowAnim>());
  const ind = useRef<HTMLDivElement>(null);
  /** the indicator: the row it marks, where it was last drawn (NaN while hidden), and its glide off that row */
  const mark = useRef({ key: null as string | null, y: NaN, glide: spring(0) });
  const stretch = useRef(new Stretch());
  /** a press, a drag once it `moved`: the slot it makes room at (`to`), or the line it would drop onto (`onto`, a key).
   *  Its release over the list ends it (`up`); every other way out ends it with nothing changed (`cancel`). */
  const drag = useRef<null | { key: string; from: number; to: number; onto: string | null; y0: number; start: number; moved: boolean }>(null);
  /** The row hover was last reported for: a move within the row after TOP held the pointer crosses no
   *  boundary in BOTTOM, so no pointerover fires — move() re-reports it (once) instead. */
  const hovered = useRef<string | null>(null);
  const [ontoKey, setOntoKey] = useState<string | null>(null);
  /** each open folder's strip, by the folder's key */
  const strips = useRef(new Map<string, HTMLDivElement | null>());
  const [closing, setClosing] = useState<number[]>([]);
  const [dragKey, setDragKey] = useState<string | null>(null);
  const isClosing = (item: Item) => item.kind === 'row' && closing.includes(item.tab.id);
  const visible = items.filter(i => !isClosing(i));
  // a closed row is gone once the store drops it or its tab
  useEffect(() => { setClosing(c => c.filter(id => items.some(i => i.kind === 'row' && i.tab.id === id && i.tab.live))); }, [items]);

  const slotOf = (key: string) => {
    const d = drag.current;
    // the loop is created once, so read the list through the ref (a closure would keep the first render's items)
    let i = visibleRef.current.findIndex(t => keyOf(t) === key);
    if (d && d.moved && key !== d.key) {
      // rows between the drag's origin and its current slot shift one pitch to make room
      if (d.from < d.to && i > d.from && i <= d.to) i--;
      else if (d.from > d.to && i >= d.to && i < d.from) i++;
    }
    return i;
  };

  const visibleRef = useRef(visible); visibleRef.current = visible;
  const open = visible.flatMap((t, i) => t.kind === 'folder' && !t.collapsed ? [{ key: keyOf(t), depth: t.depth, lines: [t, ...inside(visible, i)].map(keyOf) }] : []);
  const openRef = useRef(open); openRef.current = open;
  const activeKey = active === null ? null : `r${active}`;
  const activeRef = useRef(activeKey); activeRef.current = activeKey;
  const loop = useRef<Loop>();
  if (!loop.current) loop.current = new Loop((dt) => {
    let moving = false;
    const d = drag.current;
    for (const t of visibleRef.current) {
      const a = anim.current.get(keyOf(t));
      if (!a?.el) continue;
      const dragging = d && d.moved && d.key === keyOf(t);
      if (dragging) { a.y.x = d.y0; a.y.v = 0; moving = true; }
      else moving = step(a.y, slotOf(keyOf(t)) * pitchRef.current, K.follow[0], 26, dt) || moving;
      const scale = dragging ? (d.onto ? TABS.into : TABS.lift) : d?.onto === keyOf(t) ? TABS.host : 1;
      moving = step(a.s, scale, 500, 30, dt) || moving;
      a.el.style.transform = `translate3d(0, ${a.y.x.toFixed(2)}px, 0) scale(${a.s.x.toFixed(4)})`;
    }
    // an open folder's strip spans its lines where their springs are (a dragged one rides the pointer, not the strip)
    for (const f of openRef.current) {
      const el = strips.current.get(f.key);
      const ys = f.lines.filter(k => !(d?.moved && d.key === k)).map(k => anim.current.get(k)?.y.x).filter(y => y !== undefined);
      if (!el || !ys.length) continue;
      const top = Math.min(...ys) - chrome.rowGap, bottom = Math.max(...ys) + pitchRef.current;
      el.style.transform = `translate3d(0, ${top.toFixed(2)}px, 0)`;
      el.style.height = `${(bottom - top).toFixed(2)}px`;
    }
    // indicator: on the active row's own spring and scale, so it moves with the row exactly (settling, making room);
    // a new selection starts it where it was drawn, off the row by `glide`, which springs to 0 and stretches with its
    // own speed. Hidden while the row is held (the row wears the mark) and while the selection is elsewhere.
    const m = mark.current, key = activeRef.current;
    const a = key !== null && visibleRef.current.some(t => keyOf(t) === key) ? anim.current.get(key) : undefined;
    if (key !== m.key) { m.key = key; m.glide.x = a && !Number.isNaN(m.y) ? m.y - a.y.x : 0; }
    moving = step(m.glide, 0, K.follow[0], K.follow[1], dt) || moving;
    moving = stretch.current.speed(m.glide.v, dt, 0.35 * LIST_CALM) || moving;
    m.y = a ? a.y.x + m.glide.x : NaN;
    const sx = stretch.current.x, lift = a?.s.x ?? 1;
    if (ind.current) {
      ind.current.style.opacity = a && !(d?.moved && d.key === key) ? '1' : '0';
      ind.current.style.transform = `translate3d(0, ${(a ? m.y : 0).toFixed(2)}px, 0) scale(${(lift * squashOf(sx)).toFixed(4)}, ${(lift * sx).toFixed(4)})`;
      ind.current.style.transformOrigin = stretch.current.dir > 0 ? '50% 30%' : '50% 70%'; // the trailing edge leads the stretch
    }
    return moving;
  });

  useLayoutEffect(() => {
    // new rows start at their slot, so they appear in place (and fade in via CSS)
    visible.forEach((t, i) => { if (!anim.current.has(keyOf(t))) anim.current.set(keyOf(t), { y: spring(i * pitchRef.current), s: spring(1), el: null }); });
    // the pressed line closed or moved by the store: its press is over
    const d = drag.current;
    if (d && visible.findIndex(t => keyOf(t) === d.key) !== d.from) cancel();
    loop.current!.kick();
  });
  // the window let go of the pointer (Alt+Tab, another window), Escape, or the list went (another Space, the rail)
  useEffect(() => {
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape' && drag.current) { e.preventDefault(); e.stopPropagation(); cancel(); } };
    addEventListener('blur', cancel);
    addEventListener('keydown', key, true);
    return () => { removeEventListener('blur', cancel); removeEventListener('keydown', key, true); cancel(); loop.current!.stop(); };
  }, []);

  const close = (row: number) => {
    setClosing(c => [...c, row]);
    setTimeout(() => { anim.current.delete(`r${row}`); onClose(row); }, TABS.exitMs);
  };
  const press = (item: Item) => item.kind === 'row' ? onPick(item.tab.id) : onToggle(item.id);

  const down = (e: PointerEvent, i: number, item: Item) => {
    onHover?.('press');
    if (e.button === 1 && item.kind === 'row') { e.preventDefault(); close(item.tab.id); return; } // middle click closes
    if (e.button !== 0 || (e.target as HTMLElement).closest('.wb-tab-x, .wb-tab-sound, button.wb-tab-badge, .wb-tab-rename')) return;
    // from the press, so the release comes here wherever the pointer goes
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag.current = { key: keyOf(item), from: i, to: i, onto: null, y0: i * pitchRef.current, start: e.clientY, moved: false };
  };
  /** The press, ended: none left. */
  const take = () => {
    const d = drag.current;
    drag.current = null;
    setDragKey(null); setOntoKey(null);
    loop.current!.kick();
    return d;
  };
  const cancel = () => { if (take()?.moved) out?.cancel(); };
  const move = (item: Item) => (e: PointerEvent) => {
    const d = drag.current;
    if (!d) {
      if (e.pointerType === 'touch' || (e.target as Element).closest('[data-tip]')) return;
      const k = keyOf(item);
      if (hovered.current === k) return;
      hovered.current = k;
      onHover?.(item.kind === 'row' ? { id: item.tab.id, el: e.currentTarget as HTMLElement } : null);
      return;
    }
    // the button is up and its release went elsewhere (the host, another window)
    if (!(e.buttons & 1)) return cancel();
    const dy = e.clientY - d.start;
    if (!d.moved && Math.abs(dy) > TABS.dragStart) { d.moved = true; setDragKey(d.key); }
    if (!d.moved) return;
    const dragged = visible[d.from];
    if (dragged.kind === 'row') out?.move(dragged.tab.id, e.clientX, e.clientY);
    // 1:1 inside the list, rubber-banded past its ends
    const raw = d.from * pitchRef.current + dy, max = (visible.length - 1) * pitchRef.current;
    d.y0 = raw < 0 ? -18 * (1 - 1 / (-raw / 18 + 1)) : raw > max ? max + 18 * (1 - 1 / ((raw - max) / 18 + 1)) : raw;
    // over another line's middle it drops onto that line (if it takes it); past the middle, away from the gap, the line
    // makes room; on the near side nothing changes yet
    const at = d.y0 / pitchRef.current, slot = clamp(Math.round(at), 0, visible.length - 1);
    d.onto = null;
    if (slot !== d.to) {
      const others = visible.filter((_, j) => j !== d.from), line = others[slot < d.to ? slot : slot - 1];
      const past = (at - slot) * Math.sign(slot - d.to);
      if (past > TABS.onto || !takes(visible, visible[d.from], line)) d.to = slot;
      else if (past >= -TABS.onto) d.onto = keyOf(line);
    }
    setOntoKey(d.onto);
    loop.current!.kick();
  };
  const up = (item: Item) => {
    const d = take();
    if (!d) return;
    const target = d.onto && visible.find(t => keyOf(t) === d.onto);
    // a release the store takes (off the list: tab-drag.tsx) leaves the list as it was
    const mine = d.moved && !out?.drop();
    if (!d.moved) press(item);
    else if (mine && target) onDropOnto(visible[d.from], target);
    else if (mine && d.to !== d.from) onDrop(visible[d.from], visible[d.to], d.to > d.from);
  };

  // rows move to their touch-sized slots and back
  useEffect(() => loop.current!.kick(), [touch]);
  // the rule under the pinned rows
  const pinned = visible.filter(i => i.pinned).length;
  return <div class={`wb-tabs${rail ? ' wb-tabs-rail' : ''}${touch ? ' wb-tabs-touch' : ''}`} onPointerLeave={() => { hovered.current = null; onHover?.(null); }} style={{ height: Math.max(0, items.length * pitchRef.current - chrome.rowGap), ['--wb-accent' as string]: accent }} role="tablist" aria-orientation="vertical" aria-label="Tabs">
    {open.map(f => <div key={f.key} class="wb-folder-strip" aria-hidden="true" ref={el => { strips.current.set(f.key, el); }}
      style={rail ? undefined : { left: `${f.depth * space[5]}px` }} />)}
    <div class="wb-tab-ind" ref={ind} aria-hidden="true" />
    {pinned > 0 && pinned < visible.length && <div class="wb-tabs-rule" aria-hidden="true" style={{ transform: `translateY(${pinned * pitchRef.current - chrome.rowGap / 2 - 1}px)` }} />}
    {items.map((item, i) => {
      const key = keyOf(item), on = key === activeKey, title = item.kind === 'row' ? titleOf(item.tab) : item.name;
      const indent = rail ? undefined : { paddingLeft: `${space[4] + item.depth * space[5]}px` };
      const row = item.kind === 'row' ? item.tab : null, marks = row?.marks;
      const sound = marks?.sound === 'Muted' ? 'muted' : marks?.sound === 'Playing' ? 'speaker' : null;
      return <div key={key} ref={el => { let a = anim.current.get(key); if (!a) { a = { y: spring(i * pitchRef.current), s: spring(1), el: null }; anim.current.set(key, a); } a.el = el; if (el) el.style.transform = `translate3d(0, ${a.y.x.toFixed(2)}px, 0)`; }}
        class={`wb-tab${on ? ' wb-tab-on' : ''}${isClosing(item) ? ' wb-tab-closing' : ''}${dragKey === key ? ' wb-tab-drag' : ''}${item.pinned ? ' wb-tab-pinned' : ''}${item.kind === 'folder' ? ' wb-tab-folder' : ''}${ontoKey === key ? ' wb-tab-onto' : ''}`}
        style={indent} role="tab" aria-selected={on} aria-expanded={item.kind === 'folder' ? !item.collapsed : undefined} aria-label={rail ? title : undefined} tabIndex={on ? 0 : -1} data-squeeze=""
        onContextMenu={e => {
          e.preventDefault();
          // a right-click mid-drag ends the drag, and opens nothing
          if (drag.current?.moved) return cancel();
          take(); onHover?.('press'); onMenu(item.kind === 'row' ? { Row: item.tab.id } : { Folder: item.id }, { x: e.clientX, y: e.clientY }); }}
        onPointerDown={e => down(e, visible.indexOf(item), item)} onPointerMove={move(item)} onPointerUp={() => up(item)} onPointerCancel={cancel} onLostPointerCapture={cancel}
        // over, not enter: back on the row from one of its hints (a badge's tooltip) the row's peek is due again
        onPointerOver={e => {
          if (e.pointerType === 'touch' || drag.current || (e.target as Element).closest('[data-tip]')) return;
          hovered.current = keyOf(item);
          onHover?.(item.kind === 'row' ? { id: item.tab.id, el: e.currentTarget } : null);
        }}
        onKeyDown={e => {
          if ((e.target as HTMLElement).closest('.wb-tab-rename')) return;
          if (e.key === 'ArrowDown' || e.key === 'ArrowUp') { e.preventDefault(); const j = clamp(i + (e.key === 'ArrowDown' ? 1 : -1), 0, items.length - 1); press(items[j]); ((e.currentTarget.parentElement!.querySelectorAll('.wb-tab')[j]) as HTMLElement)?.focus(); }
          if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); press(item); }
          if ((e.key === 'Delete' || e.key === 'Backspace') && item.kind === 'row') close(item.tab.id);
        }}>
        {rail && item.kind === 'folder' && item.collapsed
          ? <span class="wb-folder-tile">{item.tabs.slice(0, TABS.tile).map(t => <Favicon key={t.id} tab={t} size="sm" />)}</span>
          : <span class="wb-tab-icon">{item.kind === 'row' ? <Favicon tab={item.tab} size={rail ? chrome.railIcon : undefined} /> : <Icon name={item.collapsed ? 'folder' : 'folderOpen'} />}
          {rail && row && (row.live || !item.pinned) && <Badge at="close" icon="close" label={`Close ${title}`} onPress={() => close(row.id)} />}
          {rail && sound && <Badge at="sound" icon={sound} label={marks!.label ?? undefined} onPress={() => onMute(row!)} />}
          {marks?.agent && <Badge at="agent" icon="sparkle" label="An agent is using this tab" />}
        </span>}
        {!rail && (item.kind === 'folder' && renaming === item.id
          ? <input class="wb-tab-rename" value={item.name} aria-label="Folder name" ref={el => { if (el && document.activeElement !== el) { el.focus(); el.select(); } }}
            onKeyDown={e => {
              if (e.key !== 'Enter' && e.key !== 'Escape') return;
              e.preventDefault();
              // Escape keeps the name (the blur that follows reads the field)
              if (e.key === 'Escape') e.currentTarget.value = item.name;
              e.currentTarget.blur();
            }}
            onBlur={e => onRename(item.id, e.currentTarget.value)} />
          : <span class="wb-tab-title">{title}</span>)}
        {!rail && item.kind === 'folder' && item.collapsed && renaming !== item.id && <FolderFaces tabs={item.tabs} />}
        {!rail && sound && <button class="wb-tab-sound" tabIndex={-1} aria-label={marks!.label ?? undefined} {...tipOf(marks!.label ?? undefined)}
          onClick={e => { e.stopPropagation(); onMute(row!); }}><Icon name={sound} /></button>}
        {!rail && marks?.agent && <button class="wb-tab-agent" tabIndex={-1} aria-label="Stop all agents" {...tipOf('An agent is using this tab. Stop all agents')}
          onClick={e => { e.stopPropagation(); onStopAgents(); }}><Icon name="agent" /></button>}
        {!rail && item.kind === 'row' && split?.includes(item.tab.id) && <span class="wb-tab-split" role="img" aria-label="In split view" {...tipOf('In split view')}><Icon name="split" size="sm" /></span>}
        {!rail && item.kind === 'row' && (item.tab.live || !item.pinned) && <button class="wb-tab-x" tabIndex={-1} aria-label={`Close ${title}`} onClick={e => { e.stopPropagation(); close(item.tab.id); }}><Icon name="close" size="sm" /></button>}
      </div>;
    })}
  </div>;
}

// @source spaces-switcher
/**
 * The Space switcher: drawn icons, a glass capsule that follows and stretches between them.
 * wubble, as 0.6.6 (crates/wubble-ui/ui/kit/chrome/space-switcher.slint SpaceCurrent, spaces-button.slint; owner,
 * 2026-11-19: every Space is switched to through the popup): the current Space's tile over the capsule in its colour
 * (it never travels; the colour still moves), then the "^": the touch kit's menu chevron in the tile's look, pointing
 * up at rest (the popup grows upward) and turning down while the popup is `open`. Either opens the Spaces popup
 * (`onToggle`, with the switcher's box), or closes it while open; a click wobbles the tile once more.
 */
export function SpaceSwitcher({ space, open, vertical, onToggle }: { space: Space; open: boolean; vertical: boolean; onToggle(box: Element): void }) {
  const [hit, setHit] = useState<[number, 'a' | 'b'] | null>(null);
  const tiles = [
    { label: `${space.name} Space`, glyph: <SpaceGlyph icon={space.icon} /> },
    { label: 'Spaces', glyph: <span class="wb-icon"><Icon name="chevron" class={`tp-chev${open ? '' : ' up'}`} /></span> },
  ];
  return <div class={`wb-spaces${vertical ? ' wb-spaces-v' : ''}`}>
    <span class="wb-spaces-ind" aria-hidden="true" style={{ background: space.accent }} />
    {tiles.map((t, i) => <button key={i} class={`wb-space${i ? '' : ' wb-space-on'}${hit && hit[0] === i ? ` wb-wob-${hit[1]}` : ''}`}
      aria-label={t.label} {...tipOf(t.label)} aria-haspopup="menu" aria-expanded={open}
      onClick={e => { setHit(h => [i, h && h[0] === i && h[1] === 'a' ? 'b' : 'a']); onToggle(e.currentTarget.parentElement!); }}>
      {t.glyph}
    </button>)}
  </div>;
}

/** A Space's icon: the design's by id; anything else (an emoji from Arc) as itself. */
export function SpaceGlyph({ icon }: { icon: string }) {
  // the Agent space's icon is lucide's bot (an earlier build saved it as the robot emoji)
  const glyph = SPACE_ICONS[icon] ?? (icon === 'agent' || icon === '\u{1F916}' ? 'agent' : undefined);
  if (!glyph) return <span class="wb-icon" aria-hidden="true">{icon}</span>;
  return <Icon name={glyph} class="wb-icon" />;
}
