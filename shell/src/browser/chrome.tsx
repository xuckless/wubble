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
// The bottom bar also holds the extensions button (no design source: beside Settings, as Arc has it; the extensions
// are in its popover, browser/extensions.tsx), and over it the card of a video in picture in picture (browser/pip-card.tsx).
// Split view (the design's layoutSplit and WebView's split grabs): while the selected row is in the Space's split, the
// loop steps the design's Split and reports each pane's box with its row (layout.content {panes}); the host shows each
// row's page there. The pages lie over BOTTOM, so what is drawn here shows only in the gaps: the seams' grabs and
// pills, the held string, and the focus ring just outside the focused pane (the design draws it just inside, over the
// page). A pane's page takes the press that focuses it (the host reports it to the store).
// The seam (the design's string: grab, drag, release, the bow, its pill and tails) is a gesture here; its release sets
// the store's mode and width (SetSidebarMode, SetSidebarWidth), and the seam's springs follow the store. A bowing
// string bends the pages themselves: their edges go to the host as tables (bow.ts, layout.content {left, right}, as
// wubble 0.6.6's bow::EdgeTable) and the host masks each page along them, only while a string bows; here the pages'
// ground is drawn bowed the same (.wb-bulge, in each page's background colour, the host's reply), so an outward bow
// shows the page's ground beyond the page's box, as the design's 72 px margin does. The sidebar's sections ride the same table. The hidden sidebar's button and its peek
// draw over the page, so they are TOP's (sidebar-float.tsx), store rows; the window's left edge asks for the peek.
// Left out until their pieces land: the Source panel, the tab peek, the tab menu, Undo.
/**
 * The window's inside: sidebar (extended / rail / hidden) and the web view's place beside it.
 * Physics runs in one Loop that writes styles directly, so nothing re-renders per frame.
 */
import { Fragment } from 'preact';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { box, request } from '../bridge';
import { Loop, clamp } from '../core/physics';
import { chrome, radius, size } from '../core/tokens';
import { act, addressOf, current, dispatch, splitShown, type Command, type State, type Store, type Tab } from './model';
import { TIPS, hoverOn, tipOf } from './notices';
import { Favicon, Icon } from './icons';
import { SpaceSwitcher, TabList } from './tabs';
import { dragOut, type DragOut } from './tab-drag';
import { Seam, SEAM } from './seam';
import { SPLIT, Split, paneEdges, stringLine, stringRect, type Bow, type PaneRect } from './split';
import { edgeAt } from './bow';
import { ExtPanel, PANEL, PANES, panelSplit, panelStops } from './ext-panel';
import { Downloads, followDownloads } from './downloads';
import { Extensions, follow } from './extensions';
import { followSite, securityOf, toggleSiteMenu } from './site';
import { PipCard } from './pip-card';
import { Badges } from './prompt';
import { DesktopLayer, lapBeam, useGlass } from './layer';
import { PrivateChip } from './private';

/** A chip at the address field's right end: its glyph, its hint (and keys), its state, whether pressing it turns
 *  something on (aria-pressed) or opens something. */
type Chip = { key: string; icon: string; tip: readonly [string, string?]; state: 'on' | 'ready' | 'rest'; toggle: boolean; run(e: MouseEvent): unknown };

// @source address-loading
/** The address bar: thin glass with a border beam that laps it while a page loads. wubble: the site button at its left
 *  end (./site.ts) and its chips at the right (the permission badges, Reader, Boost, the star), each over the glass; the
 *  text ends where they begin. */
function Address({ s, onOpen }: { s: State; onOpen: (from: { x: number; y: number }) => void }) {
  const ref = useRef<HTMLButtonElement>(null);
  const { surface, layer } = useGlass(ref, { tier: 0, r: radius.md, shadow: 0 });
  const { tab } = current(s);
  // the design's sig (tab, history position, reloads): here a count of the tab or its address changing and of loads
  // starting, so a load ending never restarts (or cuts) the beam
  const seen = useRef({ key: '', loading: false, sig: 0 }), first = useRef(true);
  const key = `${tab?.id}:${tab?.url}`, was = seen.current;
  if (key !== was.key || (tab?.loading && !was.loading)) was.sig++;
  was.key = key; was.loading = !!tab?.loading;
  useEffect(() => {
    if (first.current) { first.current = false; return; }
    return lapBeam(surface, () => layer?.wake());
  }, [was.sig]);
  // the text ends where the chips begin: their width is the pill's end padding
  const wrap = useRef<HTMLDivElement>(null), end = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    if (!wrap.current || !end.current) return;
    const ro = new ResizeObserver(() => wrap.current?.style.setProperty('--wb-end-w', `${end.current?.offsetWidth ?? 0}px`));
    ro.observe(end.current);
    return () => ro.disconnect();
  }, []);
  const a = addressOf(s);
  const security = securityOf(tab?.url);
  const site = !s.private && s.site?.boostable ? s.site : null;
  const boosted = !!site?.boosting && site.boosts.some(b => b.enabled);
  const film = (on: number) => () => { surface.film = on; layer?.wake(); };
  // the chips after the badges, in their order; one that comes enters (browser.css .wb-chip). `ready`: there to be
  // pressed (Reader on an article, Safari's); `toggle`: pressed is on (aria-pressed), else it opens something
  const chips: (Chip | false | null | undefined)[] = [
    s.reader !== 'none' && { key: 'reader', icon: 'book', tip: s.reader === 'on' ? ['Leave reader', TIPS.reader[1]] : TIPS.reader,
      state: s.reader === 'on' ? 'on' : 'ready', toggle: true, run: () => act.tool(s, 'Reader') },
    // no Boost yet: a new one, as Arc's; else the site menu, which lists them
    site && { key: 'boost', icon: 'boost', tip: [site.boosts.length ? boosted ? 'Boosts on this site' : 'Boosts for this site' : 'Boost this site'],
      state: boosted ? 'on' : 'rest', toggle: false,
      run: (e: MouseEvent) => site.boosts.length ? toggleSiteMenu(s, e.currentTarget as Element) : act.newBoost(s) },
    tab && /^https?:/.test(tab.url) && { key: 'star', icon: 'star', tip: tab.bookmarked ? ['Edit bookmark', TIPS.bookmark[1]] : TIPS.bookmark,
      state: tab.bookmarked ? 'on' : 'rest', toggle: true, run: act.bookmark },
  ];
  const indicated = s.indicators.length > 0 || s.prompt?.voice === 'Quiet';
  return <div class="wb-address-wrap" ref={wrap} data-calm={s.appearance.calm ? '' : undefined} onPointerEnter={film(1)} onPointerLeave={film(0)}>
    <button ref={ref} class="wb-address" data-squeeze="" aria-label={`Address: ${a.host}${a.path}. Search or type an address`}
      onClick={e => { const r = e.currentTarget.getBoundingClientRect(); onOpen({ x: r.left + 40, y: r.top + r.height / 2 }); }}>
      <span class="wb-address-text">{a.host}<span>{a.path}</span></span>
    </button>
    {/* the site's controls (Safari's and Arc's): the site menu, its first row Chrome's page info; a dot while the page
        has a permission or a blocked thing to show */}
    <button class={`wb-chip wb-press wb-address-site${s.surfaces.SiteMenu ? ' wb-chip-open' : ''}`} data-security={security.kind}
      data-dot={indicated ? s.indicators.some(i => i.blocked) || s.prompt?.voice === 'Quiet' ? 'blocked' : '' : undefined}
      aria-label={`Site controls: ${security.says}`} {...tipOf(`Site controls · ${security.says}`)} aria-haspopup="menu"
      aria-expanded={!!s.surfaces.SiteMenu} onClick={e => toggleSiteMenu(s, e.currentTarget)}>
      <Icon name={security.icon} size="sm" />
    </button>
    <span class="wb-address-end" ref={end}>
      <Badges s={s} />
      {chips.map(c => c && <button key={c.key} class="wb-chip wb-press" data-chip={c.key} data-state={c.state} aria-label={c.tip[0]}
        {...tipOf(...c.tip)} aria-pressed={c.toggle ? c.state === 'on' : undefined} onClick={c.run}><Icon name={c.icon} size="sm" /></button>)}
    </span>
  </div>;
}

/** An essential: the design's favourite, a row of the Space's container shown as its icon. */
function Fav({ tab, on, rail, onOpen, onMenu }: { tab: Tab; on: boolean; rail: boolean; onOpen(): void; onMenu(at: { x: number; y: number }): void }) {
  const ref = useRef<HTMLButtonElement>(null);
  const { surface, layer } = useGlass(ref, { tier: 0, r: radius.md, shadow: 0.3 });
  const [hit, setHit] = useState<'a' | 'b' | ''>('');
  return <button ref={ref} class={`wb-fav wb-press${on ? ' wb-fav-on' : ''} ${hit ? `wb-wob-${hit}` : ''}`} aria-label={tab.title || tab.url}
    onPointerEnter={() => { surface.film = 1; layer?.wake(); }} onPointerLeave={() => { surface.film = 0; layer?.wake(); }}
    onPointerDown={e => { const c = layer?.canvas.getBoundingClientRect(); if (c && layer) { layer.scene.wave(surface, e.clientX - c.left, e.clientY - c.top, 90, 0.7); layer.wake(); } }}
    onContextMenu={e => { e.preventDefault(); onMenu({ x: e.clientX, y: e.clientY }); }}
    onClick={() => { setHit(h => h === 'a' ? 'b' : 'a'); onOpen(); }}>
    <span class="wb-icon"><Favicon tab={tab} size={rail ? chrome.railIcon : undefined} /></span>
  </button>;
}

const windowCommand = (command: 'close' | 'minimize' | 'maximize') => () => request('window.command', { command });

/** The traffic lights, macOS's marks (ours: lucide has none): [label, command, glyph on the 24 grid, its stroke]. */
const LIGHTS = [
  ['Close window', 'close', 'M6.5 6.5l11 11M17.5 6.5l-11 11', 2.6], ['Minimise window', 'minimize', 'M6 12h12', 2.6],
  ['Full screen', 'maximize', 'M8 16 16 8M10 8h6v6', 2.4],
] as const;

/** `native`: the system's own window buttons stand in BOTTOM's box (macOS, state.rs Lights), which stays empty. */
export function Lights({ native }: { native: boolean }) {
  return <div class={`wb-lights${native ? ' wb-lights-native' : ''}`}>
    {LIGHTS.map(([label, command, d, w]) => <button key={command} class="wb-light" data-light={command} data-squeeze="" aria-label={label} onClick={windowCommand(command)}>
      <svg width={size.iconXs} height={size.iconXs} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width={w} stroke-linecap="round" aria-hidden="true"><path d={d} /></svg>
    </button>)}
  </div>;
}

/** The lights' boxes, for layout.content: {lights}, the group's, where macOS's own window buttons go (//wubble
 *  frame_mac.mm), and {maximize}, the maximize light's, where Windows' frame answers as its own maximize button, so
 *  hovering it opens Windows 11's Snap Layouts flyout (and its click is the frame's, not this page's). None while the
 *  lights are not on screen (a hidden sidebar is inert, the page over it). */
export const maximizeBox = () => {
  const lights = document.querySelector('.wb-lights');
  const maximize = lights?.querySelector('[data-light="maximize"]');
  return lights && maximize && !lights.closest('[inert]') ? { lights: box(lights), maximize: box(maximize) } : {};
};

/** A press on a drag area moves the window once the pointer travels this far (px) with the button held. */
const DRAG_SLOP = 4;
/** What moves the window, matched on the pressed element itself (what it holds keeps its own press): the frame and a
 *  little window's bar ([data-drag]), and the sidebar's glass where no control is (0.6.6's MoveArea under the whole
 *  sidebar): its background, its sections' gaps, the Space's name, the tab list below its rows and the bottom bar's
 *  gaps; BOTTOM's sidebar, rail or extended, and TOP's peek of a hidden one. */
const DRAG_AREAS = '[data-drag], .wb-side, .wb-side-top, .wb-lights, .wb-nav, .wb-address-row, .wb-favs, .wb-space-name, '
  + '.wb-space-name > .wb-in, .wb-tabs-wrap, .wb-side-bottom';
const dragArea = (e: Event) => (e.target as Element).matches(DRAG_AREAS);

/** The window moves from its drag areas (DRAG_AREAS): a press, then travel; a double click maximizes. A right click is
 *  not a press here: the sidebar's glass keeps its menu (sideMenu). */
export function useWindowDrag() {
  const press = useRef<{ x: number; y: number } | null>(null);
  return {
    onPointerDown: (e: PointerEvent) => { press.current = e.button === 0 && dragArea(e) ? { x: e.x, y: e.y } : null; },
    onPointerMove: (e: PointerEvent) => {
      const p = press.current;
      if (p && Math.hypot(e.x - p.x, e.y - p.y) > DRAG_SLOP) { press.current = null; request('window.drag'); }
    },
    onPointerUp: () => { press.current = null; },
    onDblClick: (e: MouseEvent) => { if (dragArea(e)) windowCommand('maximize')(); },
  };
}

/** The focus ring sits this far outside the focused pane (the page covers the inside), px. */
const RING = 1.5;
/** How far the seam's light runs along the page's top and bottom edges before it fades out, px. */
const SEAM_TAIL = 72;
/** The page's corner radius (.wb-main-in), px. */
const RADIUS = radius.lg;

const openCommand = (mode: Command['mode']) => (from: { x: number; y: number }) => request('overlay.open', { command: { mode, from } });

/** A right-click on the sidebar's glass, not on anything in it (a row or folder opens its own menu, a field Chrome's
 *  field menu): the sidebar's menu, as 0.6.6 had it (New Tab, New Space, New Folder). */
export const sideMenu = (e: MouseEvent) => {
  if (e.defaultPrevented || (e.target as Element).closest('button, input, textarea, a, [contenteditable]')) return;
  e.preventDefault();
  act.ownMenu('sidebar', { x: e.clientX, y: e.clientY });
};

/** The sidebar's sections, each riding the bowed string ([data-ride]): in BOTTOM's sidebar, and in TOP's peek of a
 *  hidden one (sidebar-float.tsx). A row dragged out of BOTTOM's list goes on to the store (`out`). */
export function SideBody({ store, compact, out }: { store: Store; compact: boolean; out?: DragOut }) {
  const s = store.state.value;
  const sp = s.spaces[s.space];
  const hidden = s.sidebar === 'hidden';
  /** A popover of TOP is open (or on its way): its button toggles it. */
  const opened = (surface: string) => s.surfaces[surface] === 'Opening' || s.surfaces[surface] === 'Open';
  const spacesOpen = opened('Spaces');
  const { tab } = current(s);
  // a right click on back or forward: the page's history there, under the button
  const history = (e: MouseEvent, forward: boolean) => {
    e.preventDefault();
    const r = (e.currentTarget as Element).getBoundingClientRect();
    if (tab) act.history(s, tab.id, forward, { x: r.left, y: r.bottom });
  };
  return <>
    <div class="wb-side-top" data-ride="">
      <Lights native={s.lights === 'Native'} />
      {!compact && <div class="wb-nav">
        <button class="wb-ib wb-press" aria-label={hidden ? 'Show sidebar' : 'Hide sidebar'} {...tipOf(...TIPS.sidebar)} onClick={() => act.sidebar(hidden ? 'extended' : 'hidden')}><Icon name="sidebar" /></button>
        <button class="wb-ib wb-press" aria-label="Back" {...tipOf(...TIPS.back)} disabled={!tab?.back} onClick={act.back}
          onContextMenu={e => history(e, false)}><Icon name="back" /></button>
        <button class="wb-ib wb-press" aria-label="Forward" {...tipOf(...TIPS.forward)} disabled={!tab?.forward} onClick={act.forward}
          onContextMenu={e => history(e, true)}><Icon name="forward" /></button>
        {tab?.loading
          ? <button class="wb-ib wb-press" aria-label="Stop" {...tipOf(...TIPS.stop)} onClick={act.stop}><Icon name="close" /></button>
          : <button class="wb-ib wb-press" aria-label="Reload" {...tipOf(...TIPS.reload)} onClick={act.reload}
              onContextMenu={e => { e.preventDefault(); act.ownMenu('reload', { x: e.clientX, y: e.clientY }); }}><Icon name="reload" /></button>}
      </div>}
    </div>
    {compact
      ? <button class="wb-ib wb-rail-addr wb-press" data-ride="" aria-label="Search or type an address" {...tipOf(...TIPS.address)} onClick={e => { const r = e.currentTarget.getBoundingClientRect(); openCommand('here')({ x: r.right, y: r.top + r.height / 2 }); }}><Icon name="search" /></button>
      : <div class="wb-address-row" data-ride=""><Address s={s} onOpen={openCommand('here')} /></div>}
    {sp.essentials.length > 0 && <div class={`wb-favs${compact ? ' wb-favs-rail' : ''}`} data-ride="" style={{ ['--wb-accent' as string]: sp.accent }}>
      {sp.essentials.map(t => <Fav key={t.id} tab={t} on={t.id === sp.active} rail={compact} onOpen={() => act.pick(store.get(), t.id)} onMenu={at => act.menu(store.get(), { Row: t.id }, at)} />)}
    </div>}
    {!compact && <div class="wb-space-name" data-ride="">
      <span key={sp.id} class="wb-in">{s.private ? <PrivateChip name={sp.name} accent={sp.accent} /> : sp.name}</span>
    </div>}
    <div class="wb-tabs-wrap" data-ride="">
      <TabList key={sp.id} items={sp.items} active={sp.active} rail={compact} touch={s.touch} accent={sp.accent} split={sp.split?.ids}
        onPick={row => act.pick(store.get(), row)} onClose={act.close} onDrop={act.drop} onDropOnto={(item, target) => act.dropOnto(store.get(), item, target)} onToggle={act.toggle}
        onMenu={(target, at) => act.menu(store.get(), target, at)} onMute={act.mute} onStopAgents={act.stopAgents} onRename={act.rename} renaming={s.renaming}
        onHover={t => t === 'press' ? hoverOn.dismiss() : t ? hoverOn.row(t.id, t.el) : hoverOn.none()} out={out} />
      <button class={`wb-newtab wb-press${compact ? ' wb-newtab-rail' : ''}`} onClick={e => { const r = e.currentTarget.getBoundingClientRect(); openCommand('new')({ x: r.left + 20, y: r.top + r.height / 2 }); }}>
        <span class="wb-tab-icon"><Icon name="plus" /></span>{!compact && <span>New tab</span>}
      </button>
    </div>
    <PipCard s={s} rail={compact} />
    <div class={`wb-side-bottom${compact ? ' wb-side-bottom-rail' : ''}`} data-ride="">
      {/* a private window is locked to its own Space (0.6.6's): no switcher */}
      {!s.private && <SpaceSwitcher space={sp} open={spacesOpen} vertical={compact}
        onToggle={el => spacesOpen ? request('overlay.close', { surface: 'Spaces' }) : request('overlay.open', { surface: 'Spaces', anchor: box(el).rect })} />}
      <Extensions open={opened('Extensions')} />
      <Downloads open={opened('Downloads')} />
      <button class="wb-ib wb-press" aria-label="Settings" {...tipOf('Settings')} onClick={() => act.openSettings(store.get())}><Icon name="settings" /></button>
    </div>
  </>;
}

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
  // @source seam
  const seamPath = useRef<SVGPathElement>(null), pill = useRef<HTMLSpanElement>(null), grab = useRef<HTMLDivElement>(null);
  const seamTails = useRef<SVGGElement>(null), seamGroup = useRef<SVGGElement>(null), bulge = useRef<SVGSVGElement>(null);
  // the rail is wider where the system's own lights stand in it (macOS)
  const railWidth = s.lights === 'Native' ? chrome.railNative : chrome.rail;
  const seam = useMemo(() => { const x = new Seam(); x.rail = railWidth; x.saved = s.width; x.mode = s.sidebar; x.w.x = x.contents.x = x.targetFor(s.sidebar); return x; }, []);
  seam.rail = railWidth;
  const [held, setHeld] = useState(false);
  // the layout follows the live width: below 140 px it's the icon rail, even mid-animation
  const [narrow, setNarrow] = useState(s.sidebar === 'rail');
  const narrowRef = useRef(narrow);
  const reported = useRef('');
  const grounds = useRef<string[]>([]);
  const layer = useContext(DesktopLayer);
  const sp = s.spaces[s.space];
  const rail = s.sidebar === 'rail';
  const hidden = s.sidebar === 'hidden';
  // @source split-layout
  const split = useMemo(() => new Split(), []);
  const shown = splitShown(sp);
  // the extension panel is one more pane of the split, at its right end, beside the split's pages or the one page
  // (ext-panel.tsx): its seam is the split's, so it resizes, bows and springs in and out as a pane does
  const pageIds = shown ? sp.split!.ids : sp.active !== null && s.panel ? [sp.active] : [];
  const ids = s.panel && pageIds.length ? [...pageIds, PANEL] : pageIds;
  split.onStops = stops => {
    const now = store.get(), at = panelSplit(stops, split.width, split.ids.includes(PANEL));
    if (at.width !== null) act.panelWidth(now, at.width);
    if (view.current.shown && at.stops.length) act.stops(now, at.stops);
  };
  split.onClosed = (id, stops) => {
    const now = store.get();
    if (id === PANEL) { setLeaving(null); if (!leaving && now.panel) act.closePanel(now); return; }
    act.unsplit(now, id);
    const at = panelSplit(stops, split.width, split.ids.includes(PANEL));
    if (at.stops.length) act.stops(now, at.stops);
  };
  const view = useRef({ shown, focus: sp.active, pane: s.panel?.kind });
  view.current = { shown, focus: sp.active, pane: s.panel?.kind };
  const [heldSeam, setHeldSeam] = useState(-1);
  // the extension panel's card and its body (the host puts the extension's page there); the panel just closed, for
  // as long as its pane springs shut
  const extCard = useRef<HTMLElement>(null), extBody = useRef<HTMLDivElement>(null);
  const [leaving, setLeaving] = useState<State['panel']>(null);
  const lastPanel = useRef(s.panel);

  const loop = useMemo(() => new Loop(dt => {
    const r = root.current, m = main.current, p = page.current;
    if (!r || !m || !p) return false;
    const W = r.clientWidth, H = r.clientHeight;
    let moving = seam.step(dt, H);
    const w = Math.max(0, seam.w.x);
    const nowNarrow = w < 140;
    if (nowNarrow !== narrowRef.current) { narrowRef.current = nowNarrow; setNarrow(nowNarrow); }
    const I = chrome.inset;
    // web view: right of the sidebar; the host puts the page in this box, or the split's pages in their panes
    const a = w > 0.5 ? w + I : 0;
    m.style.width = `${W - I * 2}px`;
    p.style.left = `${a}px`;
    const lw = p.clientWidth, lh = p.clientHeight;
    // the sidebar's string: the page's left edge (in the page's coordinates), its sections and the drawn seam follow
    // its edge table (bow.ts)
    const sideBow: Bow = { bend: seam.bend.x, gy: seam.gy - I, curve: 'seam' };
    const sideEdges = paneEdges(lh, RADIUS, sideBow);
    // sidebar: its box follows the contents spring (a beat behind the seam); fades out as it closes
    const sb = side.current;
    if (sb) {
      sb.style.width = `${Math.max(seam.contents.x, w > 100 ? SEAM.min : seam.rail)}px`;
      sb.style.opacity = (Math.min(1, w / seam.rail) ** 2).toFixed(3);
      // every section rides the bowed string at its own height (the sidebar's top is the page's), never out of the
      // sidebar's box
      const sw = sb.clientWidth;
      sb.querySelectorAll<HTMLElement>('[data-ride]').forEach(el => {
        const ride = clamp(edgeAt(sideEdges.left, el.offsetTop + el.offsetHeight / 2), -el.offsetLeft, sw - el.offsetLeft - el.offsetWidth);
        el.style.translate = `${ride.toFixed(2)}px 0`;
      });
    }
    // the drawn string: the page's border, its light running a little way along the top and bottom
    seamGroup.current?.setAttribute('transform', `translate(${I} ${I})`);
    seamPath.current?.setAttribute('d', seam.clip(a, lh, RADIUS, sideBow.gy));
    const tails = seamTails.current;
    if (tails) {
      const x0 = a + RADIUS, x1 = Math.min(lw + a - RADIUS, x0 + SEAM_TAIL);
      tails.querySelectorAll('linearGradient').forEach(g => { g.setAttribute('x1', `${x0}`); g.setAttribute('x2', `${x1}`); });
      tails.querySelectorAll('path').forEach((q, i) => q.setAttribute('d', `M${x0} ${i ? lh : 0}H${x1}`));
    }
    const gx = I + w + 4 + seam.bend.x;
    if (pill.current) pill.current.style.transform = `translate(${gx.toFixed(2)}px, ${seam.gy.toFixed(2)}px) translate(-50%, -50%)`;
    if (grab.current) grab.current.style.transform = `translateX(${(I + w + 4 - 10).toFixed(2)}px)`;
    let all: ReturnType<Split['panes']> = [];
    if (view.current.shown || split.n >= 2) {
      moving = split.step(dt, lw, lh) || moving;
      all = split.n >= 2 ? split.panes() : [];
      const panes = all.filter(q => q.id !== PANEL);
      const seams = split.seams();
      seams.forEach((sm, j) => {
        const g = p.querySelector<HTMLElement>(`.wb-split-grab[data-seam="${j}"]`);
        if (g) g.style.transform = `translateX(${(sm.x - 10).toFixed(2)}px)`;
        const pl = p.querySelector<HTMLElement>(`.wb-split-pill[data-seam="${j}"]`);
        if (pl) pl.style.transform = `translate(${(sm.x + sm.bend).toFixed(2)}px, ${sm.gy.toFixed(2)}px) translate(-50%, -50%)`;
      });
      const held = split.held >= 0 ? seams[split.held] : null;
      p.querySelector('.wb-split-line')?.setAttribute('d', held ? stringLine(held.x, lh, RADIUS, held) : '');
      const focus = view.current.shown ? panes.find(q => q.id === view.current.focus) : undefined;
      p.querySelector('.wb-split-ring')?.setAttribute('d', focus ? stringRect(focus.x0 - RING, focus.x1 + RING, lh + 2 * RING, RADIUS + RING) : '');
    }
    const panes = all.filter(q => q.id !== PANEL), tail = all.find(q => q.id === PANEL);
    // the outer pane takes the sidebar's string (the design's layoutSplit), so a bow bends the page itself: the host
    // masks each page along its edges' tables; while any bows, BOTTOM draws the pages' ground (bowed the same) where a
    // bulge leaves the page's box
    const shapes = panes.length ? panes : [{ id: -1, x0: 0, x1: lw } as PaneRect];
    shapes[0].L = sideBow;
    const edges = shapes.map(q => paneEdges(lh, RADIUS, q.L, q.R));
    const bowed = edges.some(e => e.left || e.right);
    p.classList.toggle('wb-bowed', bowed);
    // each page's ground in its own colour (the host's reply to layout.content)
    bulge.current?.querySelectorAll('path').forEach((path, i) => {
      const q = bowed ? shapes[i] : undefined;
      path.setAttribute('d', q ? stringRect(a + q.x0, a + q.x1, lh, RADIUS, q.L, q.R) : '');
      path.style.fill = grounds.current[i] ?? '';
    });
    const content = box(p);
    // the extension panel's card is the split's last pane: it follows its box, bows along its seam, and fades in with its
    // width; the host puts the extension's page in its body, along the same string
    const card = extCard.current, body = extBody.current;
    let panel: object | undefined;
    if (card && body) {
      const pw = tail ? tail.x1 - tail.x0 : 0;
      card.style.display = tail ? '' : 'none';
      if (tail) {
        card.style.left = `${a + tail.x0}px`; card.style.width = `${pw}px`;
        card.style.opacity = `${clamp(pw / SPLIT.minPane, 0, 1)}`;
        card.style.clipPath = tail.L && Math.abs(tail.L.bend) > 0.01 ? `path('${stringRect(0, pw, lh, RADIUS, tail.L)}')` : '';
        const head = body.offsetTop;
        panel = { ...box(body), ...paneEdges(lh - head, RADIUS, tail.L && { ...tail.L, gy: tail.L.gy - head }) };
      }
    }
    const report = {
      ...content, ...sideEdges, ...maximizeBox(), ...(panel ? { [PANES[view.current.pane ?? 'extension'].box]: panel } : {}),
      panes: panes.map((q, i) => ({ row: q.id, rect: { ...content.rect, x: content.rect.x + q.x0, width: q.x1 - q.x0 }, radii: content.radii, ...edges[i] })),
    };
    const key = JSON.stringify(report);
    if (key !== reported.current) { reported.current = key; request<string[]>('layout.content', report).then(g => { grounds.current = g ?? []; }); }
    follow();
    followDownloads();
    followSite(side.current);
    if (moving) layer?.wake();
    return moving;
  }), []);
  useEffect(() => { loop.kick(); return () => loop.stop(); }, []);
  // the store owns the mode and the width; the seam's springs follow them
  useEffect(() => { seam.setMode(s.sidebar); loop.kick(); }, [s.sidebar]);
  useEffect(() => { if (!seam.held) seam.saved = s.width; loop.kick(); }, [s.width]);
  // the design's: a Space's split is laid out afresh when the Space changes
  const spaceRef = useRef(s.space);
  useLayoutEffect(() => {
    if (spaceRef.current !== s.space) { spaceRef.current = s.space; split.reset(); }
    // the panel went (closed, or Chrome hid it): its card stays while the pane springs shut, then the split lets it go
    if (lastPanel.current && !s.panel && split.ids.includes(PANEL)) { setLeaving(lastPanel.current); split.close(PANEL); }
    lastPanel.current = s.panel;
    split.keep = new Set(shown ? [] : pageIds);
    split.sync(ids, s.panel && pageIds.length ? panelStops(shown ? sp.split!.stops : [], s.panel.width, page.current?.clientWidth ?? 0) : sp.split?.stops ?? []);
    loop.kick();
  }, [JSON.stringify(sp.split), s.space, JSON.stringify(ids), s.panel?.width, leaving]);
  useEffect(() => { loop.kick(); }, [sp.active, shown, s.panel?.id, s.panel?.kind, leaving]);
  useEffect(() => {
    const ro = new ResizeObserver(() => loop.kick());
    ro.observe(root.current!);
    return () => ro.disconnect();
  }, []);

  const drag = useWindowDrag();
  const out = useMemo(() => dragOut(store), []);
  // @source seam-grab
  // the seam: grab anywhere along it; the release settles the store's mode and width (the springs are this gesture's)
  const local = (e: PointerEvent) => { const q = root.current!.getBoundingClientRect(); return { x: e.clientX - q.left, y: e.clientY - q.top }; };
  const gDown = (e: PointerEvent) => { (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); const q = local(e); seam.grab(q.x, q.y, root.current!.clientHeight); setHeld(true); loop.kick(); };
  const gMove = (e: PointerEvent) => { if (!seam.held) return; const q = local(e); seam.drag(q.x, q.y); };
  const gUp = () => {
    if (!seam.held) return;
    const mode = seam.release(); setHeld(false); loop.kick();
    act.sidebar(mode);
    if (mode === 'extended') act.sidebarWidth(seam.saved);
  };
  const gKey = (e: KeyboardEvent) => {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    const dir = e.key === 'ArrowRight' ? 1 : -1;
    if (s.sidebar === 'rail' && dir > 0) { act.sidebar('extended'); return; }
    if (s.sidebar === 'extended' && dir < 0 && seam.saved <= SEAM.min) { act.sidebar('rail'); return; }
    seam.saved = clamp(seam.saved + dir * 16, SEAM.min, SEAM.max); seam.bend.v += dir * 220; seam.gy = root.current!.clientHeight / 2;
    act.sidebarWidth(seam.saved); loop.kick();
  };
  // @source split-grab
  const at = (e: PointerEvent) => { const q = page.current!.getBoundingClientRect(); return { x: e.clientX - q.left, y: e.clientY - q.top }; };
  const seams = ids.length - 1;
  // a held seam follows the pointer and lets go wherever the release lands (the capture may be lost to the page above)
  const letGo = () => { if (split.held < 0) return; split.release(); setHeldSeam(-1); loop.kick(); };

  const compact = (narrow || rail) && !(hidden && !narrow);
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
  return <div class={`wb-chrome${held ? ' wb-held' : ''}${hidden ? ' wb-hidden' : ''}`} ref={root} {...drag}>
    <div class="wb-frame-drag" data-drag="" aria-hidden="true" />
    <aside ref={side} class={`wb-side ${compact ? 'wb-side-rail' : ''}`} aria-label="Sidebar" inert={hidden}
      // a sideways two-finger scroll switches the Space (the store's touch::SpaceSwipe)
      onWheel={e => { if (!e.deltaX) return;
        // line/page modes count in lines/pages, not pixels (the scroller's scaling): unscaled, a
        // line-mode swipe needs 60 ticks where the store's SpaceSwipe threshold is 60px, so it never fires
        const k = e.deltaMode === 1 ? 32 : e.deltaMode === 2 ? (side.current?.clientHeight || window.innerHeight) : 1;
        swipe.add(e.deltaX * k, e.deltaY * k); }} onContextMenu={sideMenu}>
      <SideBody store={store} compact={compact} out={out} />
    </aside>

    <div class="wb-main" ref={main}>
      <svg class="wb-bulge" ref={bulge} aria-hidden="true">{Array.from({ length: SPLIT.maxPanes }, (_, i) => <path key={i} />)}</svg>
      <div class={`wb-main-in${seams > 0 ? ' wb-split' : ''}${heldSeam >= 0 ? ' wb-split-held' : ''}${s.pageColour ? ' wb-page-ringed' : ''}`} ref={page}
        style={s.pageColour ? { '--wb-page-ring': s.pageColour } : undefined}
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
      {(s.panel ?? leaving) && <ExtPanel panel={(s.panel ?? leaving)!} card={extCard} body={extBody}
        onClose={() => act.closePanel(store.get())} onUndock={() => act.undock(store.get())} />}
    </div>

    <svg class="wb-seam" aria-hidden="true" style={{ ['--wb-accent' as string]: sp.accent }}>
      <g ref={seamGroup} transform={`translate(${chrome.inset} ${chrome.inset})`}>
        <path ref={seamPath} />
        <g ref={seamTails}>
          <defs><linearGradient id="wb-seam-fade" gradientUnits="userSpaceOnUse" y1="0" y2="0"><stop offset="0" stop-opacity="1" /><stop offset="1" stop-opacity="0" /></linearGradient></defs>
          <path style={{ stroke: 'url(#wb-seam-fade)' }} /><path style={{ stroke: 'url(#wb-seam-fade)' }} />
        </g>
      </g>
    </svg>
    <span class="wb-pill" ref={pill} aria-hidden="true"><i /></span>
    {!hidden && <div class="wb-grab" ref={grab} role="separator" aria-orientation="vertical" aria-label="Resize sidebar. Narrow it to collapse to icons." tabIndex={0}
      aria-valuemin={SEAM.min} aria-valuemax={SEAM.max} aria-valuenow={Math.round(s.width)}
      onPointerDown={gDown} onPointerMove={gMove} onPointerUp={gUp} onPointerCancel={gUp} onKeyDown={gKey}
      onDblClick={() => act.sidebar(s.sidebar === 'rail' ? 'extended' : 'rail')} />}
    {/* the hidden sidebar peeks from the window's left edge: the store decides (SidebarPeek, sidebar-float.tsx) */}
    {hidden && <div class="wb-peek-edge" aria-hidden="true" onPointerEnter={() => request('overlay.open', { surface: 'SidebarPeek' })} />}
  </div>;
}
