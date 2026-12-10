// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/chrome.tsx. Part of wubble, GPL-3.0-only.
//
// Changed: this is BOTTOM, the window behind the page. Where the design draws the web view, .wb-main-in marks the
// page's rect: the loop reports it to the host (layout.content) whenever it changes, and the host shows the active tab
// there (the MIDDLE layer). Window controls and window moves are the host's (window.command, window.drag after the
// pointer travels, so a double click still maximizes); the command bar opens in TOP (overlay.open {command}). The
// scene behind (browser/desktop.tsx) stops at rest, so the loop wakes it while the sidebar moves, and the address
// bar's film and beam wake it too. The beam laps the bar when the tab or its address changes or a load starts.
// The sidebar is the store's (model.ts): the favourites are the Space's essentials, the list its pinned tree and rows,
// the switcher its Spaces; every gesture is a store action. The switcher is 0.6.6's (tabs.tsx SpaceSwitcher): it opens
// the Spaces popup in TOP (overlay.open {surface: Spaces, anchor}: its box) and closes it while the store has it open.
// The bottom bar also holds the extensions strip (no design source: beside Settings, as Arc has it;
// browser/extensions.tsx), and over it the card of a video in picture in picture (browser/pip-card.tsx).
// Split view (the design's layoutSplit and WebView's split grabs): while the selected row is in the Space's split, the
// loop steps the design's Split and reports each pane's box with its row (layout.content {panes}); the host shows each
// row's page there. The pages lie over BOTTOM, so what is drawn here shows only in the gaps: the seams' grabs and
// pills, the held string, and the focus ring just outside the focused pane (the design draws it just inside, over the
// page). A pane's page takes the press that focuses it (the host reports it to the store).
// Left out until their pieces land: the seam's string (grab, bow, pill, tails), the Source panel, the tab peek, the tab
// menu, Undo, and the hidden sidebar's edge peek and floating button (both draw over the page, so they need TOP).
/**
 * The window's inside: sidebar (extended / rail / hidden) and the web view's place beside it.
 * Physics runs in one Loop that writes styles directly, so nothing re-renders per frame.
 */
import { Fragment } from 'preact';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { box, request } from '../bridge';
import { Loop, reducedMotion } from '../core/physics';
import { chrome } from '../core/tokens';
import { act, addressOf, current, dispatch, splitShown, type Command, type State, type Store, type Tab } from './model';
import { hoverOn, tipOf } from './notices';
import { Favicon, Icon } from './icons';
import { SpaceSwitcher, TabList } from './tabs';
import { Seam, SEAM } from './seam';
import { Split, stringLine, stringRect } from './split';
import { Extensions, follow } from './extensions';
import { PipCard } from './pip-card';
import { DesktopLayer, useGlass } from './layer';

// @source address-loading
/** The address bar: thin glass with a border beam that laps it while a page loads. */
function Address({ s, onOpen }: { s: State; onOpen: (from: { x: number; y: number }) => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  const { surface, layer } = useGlass(ref, { tier: 0, r: 12, shadow: 0 });
  const { tab } = current(s);
  // the design's sig (tab, history position, reloads): here a count of the tab or its address changing and of loads
  // starting, so a load ending never restarts (or cuts) the beam
  const seen = useRef({ key: '', loading: false, sig: 0 }), first = useRef(true);
  const key = `${tab?.id}:${tab?.url}`, was = seen.current;
  if (key !== was.key || (tab?.loading && !was.loading)) was.sig++;
  was.key = key; was.loading = !!tab?.loading;
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    // the beam laps the bar on an ease-out and fades as it slows: it brightens in 120 ms, then from 35%
    // of the way its strength eases to zero (smootherstep, squared so the last of it lingers) while
    // its tail grows longer, like a comet thinning out. 1500 ms in all.
    const t0 = performance.now(), D = 1500;
    surface.beam = { head: 0, length: 0.35, strength: 0, hue: Math.random() };
    let raf = 0;
    const tick = (now: number) => {
      const k = Math.min(1, (now - t0) / D), e = 1 - Math.pow(1 - k, 3);
      const f = Math.min(1, Math.max(0, (k - 0.35) / 0.65)), fade = 1 - f * f * f * (f * (f * 6 - 15) + 10);
      surface.beam!.head = 0.08 + e * 1.35;
      surface.beam!.length = 0.35 + 0.3 * f;
      surface.beam!.strength = Math.min(1, k * 12.5) * fade * fade;
      layer?.wake();
      if (k < 1) raf = requestAnimationFrame(tick); else surface.beam = undefined;
    };
    if (!reducedMotion()) raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [was.sig]);
  const a = addressOf(s);
  const secure = tab?.url.startsWith('https:');
  return <button ref={ref} class="wb-address" data-squeeze="" aria-label={`Address: ${a.host}${a.path}. Search or type an address`}
    onPointerEnter={() => { surface.film = 1; layer?.wake(); }} onPointerLeave={() => { surface.film = 0; layer?.wake(); }}
    onClick={e => { const r = e.currentTarget.getBoundingClientRect(); onOpen({ x: r.left + 40, y: r.top + r.height / 2 }); }}>
    <Icon name={secure ? 'lock' : 'bubble'} size={13} stroke={1.9} class="wb-address-icon" />
    <span class="wb-address-text">{a.host}<span>{a.path}</span></span>
  </button>;
}

/** An essential: the design's favourite, a row of the Space's container shown as its icon. */
function Fav({ tab, on, onOpen }: { tab: Tab; on: boolean; onOpen(): void }) {
  const ref = useRef<HTMLButtonElement>(null);
  const { surface, layer } = useGlass(ref, { tier: 0, r: 12, shadow: 0.3 });
  const [hit, setHit] = useState<'a' | 'b' | ''>('');
  return <button ref={ref} class={`wb-fav wb-press${on ? ' wb-fav-on' : ''} ${hit ? `wb-wob-${hit}` : ''}`} aria-label={tab.title || tab.url}
    onPointerEnter={() => { surface.film = 1; layer?.wake(); }} onPointerLeave={() => { surface.film = 0; layer?.wake(); }}
    onPointerDown={e => { const c = layer?.canvas.getBoundingClientRect(); if (c && layer) { layer.scene.wave(surface, e.clientX - c.left, e.clientY - c.top, 90, 0.7); layer.wake(); } }}
    onClick={() => { setHit(h => h === 'a' ? 'b' : 'a'); onOpen(); }}>
    <span class="wb-icon"><Favicon tab={tab} size={18} /></span>
  </button>;
}

const windowCommand = (command: 'close' | 'minimize' | 'maximize') => () => request('window.command', { command });

export function Lights() {
  return <div class="wb-lights">
    <button class="wb-light" data-squeeze="" aria-label="Close window" onClick={windowCommand('close')}><Icon name="close" size={9} stroke={2.6} /></button>
    <button class="wb-light" data-squeeze="" aria-label="Minimise window" onClick={windowCommand('minimize')}><Icon name="M6 12h12" size={9} stroke={2.6} /></button>
    <button class="wb-light" data-squeeze="" aria-label="Full screen" onClick={windowCommand('maximize')}><Icon name="M8 16 16 8M10 8h6v6" size={9} stroke={2.4} /></button>
  </div>;
}

/** A press on a [data-drag] area moves the window once the pointer travels this far (px) with the button held. */
const DRAG_SLOP = 4;

/** The window moves from its frame ([data-drag]): a press, then travel; a double click maximizes. */
export function useWindowDrag() {
  const press = useRef<{ x: number; y: number } | null>(null);
  return {
    onPointerDown: (e: PointerEvent) => { press.current = e.button === 0 && (e.target as Element).hasAttribute('data-drag') ? { x: e.x, y: e.y } : null; },
    onPointerMove: (e: PointerEvent) => {
      const p = press.current;
      if (p && Math.hypot(e.x - p.x, e.y - p.y) > DRAG_SLOP) { press.current = null; request('window.drag'); }
    },
    onPointerUp: () => { press.current = null; },
    onDblClick: (e: MouseEvent) => { if ((e.target as Element).hasAttribute('data-drag')) windowCommand('maximize')(); },
  };
}

/** The focus ring sits this far outside the focused pane (the page covers the inside), px. */
const RING = 1.5;

/** A sideways scroll over the sidebar, summed per frame: a touchpad's wheel stream is one store action a frame, the same
 *  totals (the host stamps the time). */
const swipe = {
  dx: 0, dy: 0, raf: 0,
  add(dx: number, dy: number) {
    swipe.dx += dx; swipe.dy += dy;
    swipe.raf ||= requestAnimationFrame(() => {
      dispatch({ type: 'SidebarScroll', dx: swipe.dx, dy: swipe.dy });
      swipe.dx = swipe.dy = swipe.raf = 0;
    });
  },
};

export function Chrome({ store }: { store: Store }) {
  const s = store.state.value;
  const root = useRef<HTMLDivElement>(null), side = useRef<HTMLElement>(null), main = useRef<HTMLDivElement>(null), page = useRef<HTMLDivElement>(null);
  const seam = useMemo(() => { const x = new Seam(); x.saved = s.width; x.mode = s.sidebar; x.w.x = x.contents.x = x.targetFor(s.sidebar); return x; }, []);
  // the layout follows the live width: below 140 px it's the icon rail, even mid-animation
  const [narrow, setNarrow] = useState(s.sidebar === 'rail');
  const narrowRef = useRef(narrow);
  const reported = useRef('');
  const layer = useContext(DesktopLayer);
  const sp = s.spaces[s.space];
  const rail = s.sidebar === 'rail';
  const hidden = s.sidebar === 'hidden';
  // @source split-layout
  const split = useMemo(() => new Split(), []);
  split.onStops = stops => act.stops(store.get(), stops);
  split.onClosed = (id, stops) => { const now = store.get(); act.unsplit(now, id); if (stops.length) act.stops(now, stops); };
  const shown = splitShown(sp);
  const view = useRef({ shown, focus: sp.active });
  view.current = { shown, focus: sp.active };
  const [heldSeam, setHeldSeam] = useState(-1);

  const loop = useMemo(() => new Loop(dt => {
    const r = root.current, m = main.current, p = page.current;
    if (!r || !m || !p) return false;
    const W = r.clientWidth;
    let moving = seam.step(dt);
    const w = Math.max(0, seam.w.x);
    const nowNarrow = w < 140;
    if (nowNarrow !== narrowRef.current) { narrowRef.current = nowNarrow; setNarrow(nowNarrow); }
    const I = chrome.inset;
    // sidebar: its box follows the contents spring (a beat behind the seam); fades out as it closes
    const sb = side.current;
    if (sb) {
      sb.style.width = `${Math.max(seam.contents.x, w > 100 ? SEAM.min : SEAM.rail)}px`;
      sb.style.opacity = (Math.min(1, w / SEAM.rail) ** 2).toFixed(3);
    }
    // web view: right of the sidebar; the host puts the page in this box, or the split's pages in their panes
    const a = w > 0.5 ? w + I : 0;
    m.style.width = `${W - I * 2}px`;
    p.style.left = `${a}px`;
    const lw = p.clientWidth, lh = p.clientHeight;
    let panes: ReturnType<Split['panes']> = [];
    if (view.current.shown) {
      moving = split.step(dt, lw, lh) || moving;
      panes = split.n >= 2 ? split.panes() : [];
      const seams = split.seams();
      seams.forEach((sm, j) => {
        const g = p.querySelector<HTMLElement>(`.wb-split-grab[data-seam="${j}"]`);
        if (g) g.style.transform = `translateX(${(sm.x - 10).toFixed(2)}px)`;
        const pl = p.querySelector<HTMLElement>(`.wb-split-pill[data-seam="${j}"]`);
        if (pl) pl.style.transform = `translate(${(sm.x + sm.bend).toFixed(2)}px, ${sm.gy.toFixed(2)}px) translate(-50%, -50%)`;
      });
      const held = split.held >= 0 ? seams[split.held] : null;
      p.querySelector('.wb-split-line')?.setAttribute('d', held ? stringLine(held.x, lh, 14, held) : '');
      const focus = panes.find(q => q.id === view.current.focus);
      p.querySelector('.wb-split-ring')?.setAttribute('d', focus ? stringRect(focus.x0 - RING, focus.x1 + RING, lh + 2 * RING, 14 + RING) : '');
    }
    const content = box(p);
    const report = { ...content, panes: panes.map(q => ({ row: q.id, rect: { ...content.rect, x: content.rect.x + q.x0, width: q.x1 - q.x0 }, radii: content.radii })) };
    const key = JSON.stringify(report);
    if (key !== reported.current) { reported.current = key; request('layout.content', report); }
    follow();
    if (moving) layer?.wake();
    return moving;
  }), []);
  useEffect(() => { loop.kick(); return () => loop.stop(); }, []);
  useEffect(() => { seam.mode = s.sidebar; loop.kick(); }, [s.sidebar]);
  // the design's: a Space's split is laid out afresh when the Space changes
  const spaceRef = useRef(s.space);
  useLayoutEffect(() => {
    if (spaceRef.current !== s.space) { spaceRef.current = s.space; split.reset(); }
    split.sync(sp.split?.ids ?? [], sp.split?.stops ?? []); loop.kick();
  }, [JSON.stringify(sp.split), s.space]);
  useEffect(() => { loop.kick(); }, [sp.active, shown]);
  useEffect(() => {
    const ro = new ResizeObserver(() => loop.kick());
    ro.observe(root.current!);
    return () => ro.disconnect();
  }, []);

  const drag = useWindowDrag();
  // @source split-grab
  const at = (e: PointerEvent) => { const r = page.current!.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top }; };
  const seams = shown && sp.split ? sp.split.ids.length - 1 : 0;
  // a held seam follows the pointer and lets go wherever the release lands (the capture may be lost to the page above)
  const letGo = () => { if (split.held < 0) return; split.release(); setHeldSeam(-1); loop.kick(); };

  const openCommand = (mode: Command['mode']) => (from: { x: number; y: number }) => request('overlay.open', { command: { mode, from } });
  const cycleSidebar = () => act.sidebar(s.sidebar === 'hidden' ? 'extended' : 'hidden');
  const compact = (narrow || rail) && !(hidden && !narrow);
  /** A popover of TOP is open (or on its way): its button toggles it. */
  const opened = (surface: string) => s.surfaces[surface] === 'Opening' || s.surfaces[surface] === 'Open';
  const spacesOpen = opened('Spaces');

  const { tab } = current(s);
  // the last pointer's kind sizes the chrome (the store's touch::InputKind): a finger while mouse-sized, a real mouse
  // while touch-sized
  useEffect(() => {
    const touched = (e: PointerEvent) => {
      const kind = e.pointerType === 'touch' ? 'Touch' : e.pointerType === 'mouse' ? 'MouseMove' : null;
      if (kind && (kind === 'Touch') !== store.get().touch) dispatch({ type: 'Pointer', input: { [kind]: { x: e.screenX, y: e.screenY } } });
    };
    addEventListener('pointerdown', touched, true);
    addEventListener('pointermove', touched, true);
    return () => { removeEventListener('pointerdown', touched, true); removeEventListener('pointermove', touched, true); };
  }, []);
  return <div class={`wb-chrome${hidden ? ' wb-hidden' : ''}`} ref={root} {...drag}>
    <div class="wb-frame-drag" data-drag="" aria-hidden="true" />
    <aside ref={side} class={`wb-side ${compact ? 'wb-side-rail' : ''}`} aria-label="Sidebar" inert={hidden}
      // a sideways two-finger scroll switches the Space (the store's touch::SpaceSwipe); the input kind sizes the rows
      onWheel={e => { if (e.deltaX) swipe.add(e.deltaX, e.deltaY); }}>
      <div class="wb-side-top" data-drag="">
        <Lights />
        {!compact && <div class="wb-nav">
          <button class="wb-ib wb-press" aria-label={hidden ? 'Show sidebar' : 'Hide sidebar'} {...tipOf(0)} onClick={cycleSidebar}><Icon name="sidebar" /></button>
          <button class="wb-ib wb-press" aria-label="Back" {...tipOf(1)} disabled={!tab?.back} onClick={act.back}><Icon name="back" /></button>
          <button class="wb-ib wb-press" aria-label="Forward" {...tipOf(2)} disabled={!tab?.forward} onClick={act.forward}><Icon name="forward" /></button>
          <button class="wb-ib wb-press" aria-label="Reload" {...tipOf(3)} onClick={act.reload}><Icon name="reload" /></button>
        </div>}
      </div>
      {compact
        ? <button class="wb-ib wb-rail-addr wb-press" aria-label="Search or type an address" {...tipOf(4)} onClick={e => { const r = e.currentTarget.getBoundingClientRect(); openCommand('here')({ x: r.right, y: r.top + r.height / 2 }); }}><Icon name="search" /></button>
        : <Address s={s} onOpen={openCommand('here')} />}
      {sp.essentials.length > 0 && <div class={`wb-favs${compact ? ' wb-favs-rail' : ''}`} style={{ ['--wb-accent' as string]: sp.accent }}>
        {sp.essentials.map(t => <Fav key={t.id} tab={t} on={t.id === sp.active} onOpen={() => act.pick(store.get(), t.id)} />)}
      </div>}
      {!compact && <div class="wb-space-name">
        <span key={sp.id} class="wb-in">{sp.name}</span>
      </div>}
      <div class="wb-tabs-wrap" onDblClick={e => { if (e.target === e.currentTarget) openCommand('new')({ x: e.clientX, y: e.clientY }); }}>
        <TabList key={sp.id} items={sp.items} active={sp.active} rail={compact} touch={s.touch} accent={sp.accent} split={sp.split?.ids}
          onPick={row => act.pick(store.get(), row)} onClose={act.close} onDrop={act.drop} onToggle={act.toggle}
          onMenu={(target, at) => act.menu(store.get(), target, at)} onMute={act.mute} onRename={act.rename} renaming={s.renaming}
          onHover={t => t === 'press' ? hoverOn.dismiss() : t ? hoverOn.row(t.id, t.el) : hoverOn.none()} />
        <button class={`wb-newtab wb-press${compact ? ' wb-newtab-rail' : ''}`} onClick={e => { const r = e.currentTarget.getBoundingClientRect(); openCommand('new')({ x: r.left + 20, y: r.top + r.height / 2 }); }}>
          <span class="wb-tab-icon"><Icon name="plus" size={15} stroke={2} /></span>{!compact && <span>New tab</span>}
        </button>
      </div>
      <PipCard s={s} rail={compact} />
      <div class={`wb-side-bottom${compact ? ' wb-side-bottom-rail' : ''}`}>
        <SpaceSwitcher space={sp} open={spacesOpen} vertical={compact}
          onToggle={el => spacesOpen ? request('overlay.close', { surface: 'Spaces' }) : request('overlay.open', { surface: 'Spaces', anchor: box(el).rect })} />
        <Extensions vertical={compact} open={opened('Extensions')} />
        <button class="wb-ib wb-press" aria-label="Settings" {...tipOf(5)} onClick={() => act.openSettings(store.get())}><Icon name="settings" /></button>
      </div>
    </aside>

    <div class="wb-main" ref={main}>
      <div class={`wb-main-in${shown ? ' wb-split' : ''}${heldSeam >= 0 ? ' wb-split-held' : ''}`} ref={page}
        onPointerMove={e => { if (split.held >= 0) { const q = at(e); split.drag(q.x, q.y); } }} onPointerUp={letGo} onPointerCancel={letGo}>
        {shown && <svg class="wb-split-svg" aria-hidden="true"><path class="wb-split-ring" style={{ stroke: sp.accent, translate: `0 ${-RING}px` }} /><path class="wb-split-line" /></svg>}
        {Array.from({ length: seams }, (_, j) => <Fragment key={j}>
          <span class={`wb-pill wb-split-pill${heldSeam === j ? ' wb-pill-held' : ''}`} data-seam={j} aria-hidden="true"><i /></span>
          <div class="wb-split-grab" data-seam={j} role="separator" aria-orientation="vertical" tabIndex={0}
            aria-label="Resize pages. Drag far to close one; double-click to even them out."
            onPointerDown={e => { (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); const q = at(e); split.grab(j, q.x, q.y); setHeldSeam(j); loop.kick(); }}
            onDblClick={() => { split.even(); loop.kick(); }}
            onKeyDown={e => { if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return; e.preventDefault(); split.nudge(j, e.key === 'ArrowRight' ? 1 : -1); loop.kick(); }} />
        </Fragment>)}
      </div>
    </div>
  </div>;
}
