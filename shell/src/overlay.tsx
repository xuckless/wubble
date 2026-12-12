// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// TOP (chrome://wubble/overlay.html): the command bar and the peek over the page, each following its phase in the
// store (wubble-core surface.rs, read by the host) exactly. The command bar:
//   opening  the bar enters; when its entrance ends it reports its panel (overlay.open {panels}), the host blurs
//            under it and the state is open;
//   open     the panel is reported again whenever it changes (its rows change its height, the window resizes);
//   closing  the bar leaves; when its exit ends it says so (overlay.close {done: true}) and the host hides TOP;
//   closed   nothing is shown.
// The peek (Peek; browser/glance.tsx): opening, it reports its card at once (overlay.open {surface: Peek, panels}) and
// the host shows the peeked page in it once open; closing, the host takes the page away and the scrim fades, then it
// says so (overlay.close {surface: Peek, done: true}). The command bar opens over it.
// The sheet (Sheet; browser/sheet.tsx) shows the store's ask for this window (`ask`: an agent app's, or a page's
// question) over both; once in, it reports its panel (overlay.open {surface: Sheet}); the answer closes it
// (sheet.answer, then SheetAnswered), and once out it says so (overlay.close {surface: Sheet, done: true}).
// The extensions popover (Extensions; browser/extensions-popover.tsx) opens from BOTTOM's extensions button and lives
// as the Spaces popup does; so does the downloads popover (Downloads; browser/downloads-popover.tsx) from its button, or
// where Chrome would have shown its download bubble. The video controls (VideoStrip; browser/video-strip.tsx) show over a page's video as the
// store decides: entered, they report their panels (overlay.open {surface: VideoStrip, panels}), again as the video
// moves; out, they say so. TOP takes the pointer over those panels alone while they are all it shows, never the focus.
// The Spaces popup (Spaces; browser/spaces-menu.tsx) opens from BOTTOM's switcher (overlay.open {surface: Spaces,
// anchor}: its box in the window, which is TOP's page too); it follows its phases as the command bar does (overlay.open
// {surface: Spaces, panels} once in, overlay.close {surface: Spaces, done: true} once out), over the whole window rather
// than the page's rect, and translucent only while the host blurs under it.
// The context menu (Menu; browser/tab-menu.tsx) opens from a right-click on a BOTTOM row or folder (OpenMenu), or is
// Chrome's (a page's, a field's in wubble's own UI: the host's ChromeMenu), over the command bar and the popovers: the
// store holds its entries, where and its open submenus (State.menu) and it lives as the Spaces popup does, its panels
// reported as each comes in; a pick is MenuPick {index}, a submenu MenuSub {open}, a click away or Escape closes it
// (overlay.close {surface: Menu}).
// The notices (browser/notices.tsx: the tab peek, the tooltip, the status bubble, the toast) show over the page as the
// store's hover machines decide, each a surface of its own; what they show is the store's (`notices`), the status
// bubble's page box and the peek's picture the host's (`notices` here).
// The hidden sidebar's button and peek (SidebarButton, SidebarPeek; browser/sidebar-float.tsx) show as the store decides
// (while the sidebar is hidden; the peek when BOTTOM's left edge asks): once in they report their boxes, where TOP takes
// the pointer, as the video controls do; the button fades out before it says it is out, the peek leaves at once.
// The page tools (wubble-core pagetools.rs; the host's `tools`): the reader's dock (ReaderDock; browser/reader-controls.tsx) at the page's foot while the
// selected page's reader is on, which takes the pointer over its panel as the video controls do and writes the reader's
// settings (SetPageTools); the screenshot picker (ShotPicker; browser/shot-overlay.tsx) over the page, which takes all
// of TOP and reports a drag (shot.pick), a capture or a cancel (PageTool). Each says it is in (overlay.open) and out
// (overlay.close {done: true}); only the store closes them.
// The autoscroll's pointer (Autoscroll; browser/autoscroll.tsx) is drawn where the page's middle-click autoscroll runs, in
// place of the system pointer the host hides: it takes no pointer at all, reports no panels, and says it is in and out.
// A row dragged out of BOTTOM's tab list (TabDrag; browser/tab-drag.tsx) draws its ghost and the split's drop zone the
// same way.
// Password autofill (Autofill, PasswordChip, PasswordPrompt; browser/autofill.tsx): Chrome's dropdown under its field,
// the key chip and the offer to save, never focused: the host keeps a press on them from TOP and the page and sends it
// as a point (`overlay.press`), clicked here.
// The permission prompt (Permission; browser/prompt.tsx) shows the window's loud prompt under the address field's site
// icon (the host's `siteIcon`), else at the page's top left: in, it reports its panel, where TOP takes the pointer, never
// the keys; out, it says so. Only the store closes it (an answer, or Chrome dropping the prompt).
// Every state comes from the host (an `overlay` event, or a reply), with what opened the bar, the page's rect (the bar
// lies over the page, as the design's lies in its web view) and whether GPU glass is there; the bar is translucent
// only while the host blurs under it.
import './core/type.css';
import './core/wubble.css';
import './browser/browser.css';
import { signal } from '@preact/signals';
import { render, type ComponentChildren } from 'preact';
import { useEffect, useRef } from 'preact/hooks';
import { box, on, request, watch } from './bridge';
import { squeeze } from './core/squeeze';
import { glass, tokenCss } from './core/tokens';
import { Sheet, type Ask } from './browser/sheet';
import { CommandBar } from './browser/command';
import { Glance } from './browser/glance';
import { act, createStore, current, type Command, type Menu } from './browser/model';
import { SpacesMenu } from './browser/spaces-menu';
import type { Rect } from './browser/popover';
import { ExtensionsPopover } from './browser/extensions-popover';
import { DownloadsPopover } from './browser/downloads-popover';
import { VideoStrip, type StripVideo } from './browser/video-strip';
import { TabMenu } from './browser/tab-menu';
import { StatusBubble, TabPeek, Toast, Tooltip } from './browser/notices';
import { SidebarButton, SidebarPeek } from './browser/sidebar-float';
import { BoostEditor, SiteMenu } from './browser/boosts';
import { ReaderControls } from './browser/reader-controls';
import { ShotOverlay } from './browser/shot-overlay';
import { AutoscrollCursor } from './browser/autoscroll';
import { FindBar } from './browser/find-bar';
import { TabDragGhost } from './browser/tab-drag';
import { PasswordChip, PasswordDropdown, PasswordPrompt } from './browser/autofill';
import { PermissionPrompt } from './browser/prompt';
import { useEntered, useGone } from './browser/notices';
import type { PageToolPrefs } from './browser/model';

type Phase = 'closed' | 'opening' | 'open' | 'closing';
interface OverlayState {
  state: Phase; peek: Phase; sheet: Phase; spaces: Phase; extensions: Phase; downloads: Phase; menu: Phase; strip: Phase; button: Phase; sidebarPeek: Phase; ask: Ask | null; command: Partial<Command>; content: Rect;
  /** the site menu, the Boost editor (browser/boosts.tsx) */
  site: Phase; boost: Phase;
  /** the find bar (browser/find-bar.tsx) */
  find: Phase;
  /** the box of the button a popover opened from (the Spaces switcher, the extensions button) */
  anchor: Rect; glass: boolean;
  /** where the downloads popover hangs (its button, else the page's top right corner) */
  downloadsAnchor: Rect;
  /** the video under the video controls, while they show */
  video: StripVideo | null;
  /** the host's part of the notices: the status bubble's page and corner, the tab peek's picture */
  notices?: { status: { box: Rect | null; mirrored: boolean }; thumb: { row: number; src: string } };
  /** the page tools (WubbleHostView::PageToolsState) */
  tools: PageTools;
  /** the address field's site icon, where the permission prompt hangs; null while it is not on screen */
  siteIcon?: Rect | null;
  /** each surface's place in TOP's stack, by name (surface.rs STACK) */
  z?: Record<string, number>;
}
/** The reader's dock's and the screenshot picker's phases, the page tools' settings and the selected page's box in the
 *  window. */
interface PageTools { reader: Phase; prefs: PageToolPrefs | null; shot: Phase; page: Rect }

const store = createStore();
// `n` counts the openings: each one is a fresh bar
const none: Rect = { x: 0, y: 0, width: 0, height: 0 };
const tools: PageTools = { reader: 'closed', prefs: null, shot: 'closed', page: none };
const overlay = signal<OverlayState & { n: number }>({ state: 'closed', peek: 'closed', sheet: 'closed', spaces: 'closed', extensions: 'closed', downloads: 'closed', menu: 'closed', strip: 'closed', button: 'closed', sidebarPeek: 'closed', site: 'closed', boost: 'closed', find: 'closed', ask: null, command: {}, content: none, anchor: none, downloadsAnchor: none, glass: false, video: null, tools, n: 0 });
const follow = (next: OverlayState) => {
  const was = overlay.value;
  // a leaving sheet keeps the ask it showed, leaving controls the video they showed
  overlay.value = {
    ...next, ask: next.ask ?? (next.sheet !== 'closed' ? was.ask : null), video: next.video ?? (next.strip !== 'closed' ? was.video : null),
    n: was.n + (next.state === 'opening' && was.state !== 'opening' ? 1 : 0),
  };
};
watch<OverlayState>('overlay.state', 'overlay', follow);
on<{ x: number; y: number }>('overlay.press', ({ x, y }) =>
  document.elementFromPoint(x, y)?.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, clientX: x, clientY: y })));

function Overlay() {
  const o = overlay.value;
  const bar = useRef<HTMLDivElement>(null);
  const sheet = useRef<HTMLDivElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const exts = useRef<HTMLDivElement>(null), dls = useRef<HTMLDivElement>(null);
  const tabMenu = useRef<HTMLDivElement>(null), root = useRef<HTMLElement>(document.body);
  // a leaving menu keeps the entries it showed
  const shownMenu = useRef<Menu | null>(null);
  const s = store.state.value;
  if (s.menu) shownMenu.current = s.menu;
  else if (o.menu === 'closed') shownMenu.current = null;
  const m = shownMenu.current;
  const strip = useRef<HTMLDivElement>(null), tab = useRef<HTMLButtonElement>(null), speeds = useRef<HTMLDivElement>(null);
  const floatButton = useRef<HTMLButtonElement>(null), sidePeek = useRef<HTMLElement>(null);
  /** Reports a surface's panels on screen (the host blurs under a transient one's): the command bar's (CommandBar), a
   *  popup's, the video controls'. */
  const present = (surface: string, ...panels: (HTMLElement | null)[]) => {
    const shown = panels.filter((p): p is HTMLElement => !!p);
    if (shown.length) request<OverlayState>('overlay.open', { surface, panels: shown.map(p => ({ ...box(p), blur: glass.thick.blur })) }).then(follow);
  };
  const close = (surface: string) => request<OverlayState>('overlay.close', { surface, done: true }).then(follow);
  const glassOn = o.glass && o.state === 'open';
  useEffect(() => {
    if (!glassOn || !bar.current) return;
    const again = () => present('CommandBar', bar.current);
    const ro = new ResizeObserver(again);
    ro.observe(bar.current);
    addEventListener('resize', again);
    return () => { ro.disconnect(); removeEventListener('resize', again); };
  }, [glassOn, o.n]);
  const menuGlass = o.glass && o.spaces === 'open';
  useEffect(() => {
    if (!menuGlass || !menu.current) return;
    // its rows change its height (a Space made in another window)
    const ro = new ResizeObserver(() => present('Spaces', menu.current));
    ro.observe(menu.current);
    return () => ro.disconnect();
  }, [menuGlass]);
  const tabMenuGlass = o.glass && o.menu === 'open';
  const extsGlass = o.glass && o.extensions === 'open';
  useEffect(() => {
    if (!extsGlass || !exts.current) return;
    const ro = new ResizeObserver(() => present('Extensions', exts.current));
    ro.observe(exts.current);
    return () => ro.disconnect();
  }, [extsGlass]);
  const dlsGlass = o.glass && o.downloads === 'open';
  useEffect(() => {
    if (!dlsGlass || !dls.current) return;
    const ro = new ResizeObserver(() => present('Downloads', dls.current));
    ro.observe(dls.current);
    return () => ro.disconnect();
  }, [dlsGlass]);
  // the video controls follow their video (a scroll, the time, the menu): their panels again whenever they render open
  const v = o.video;
  const stripUi = v && v.ui !== 'Dismissed' ? v.ui : null;
  useEffect(() => {
    if (o.strip === 'open' && stripUi) present('VideoStrip', strip.current, tab.current, speeds.current);
  // (the save button and its menu's length change the panels too)
  }, [o.strip, JSON.stringify(v?.box), JSON.stringify(stripUi), !!v?.save, v?.save?.rows.length, v?.save?.jobs.length]);
  // leaving with nothing drawn (dismissed, the video gone): out at once
  useEffect(() => { if (o.strip === 'closing' && !stripUi) close('VideoStrip'); }, [o.strip, !stripUi]);
  // the hidden sidebar's peek leaves at once, as the design's unmounts
  useEffect(() => { if (o.sidebarPeek === 'closing') close('SidebarPeek'); }, [o.sidebarPeek]);
  // the Boost editor: the store forgets it as it closes, so it leaves showing what it showed
  const editor = useRef(s.editor);
  if (s.editor) editor.current = s.editor;
  const boost = useRef<HTMLDivElement>(null), site = useRef<HTMLDivElement>(null);
  useEffect(() => { if (o.boost === 'closing' && !editor.current) close('Boost'); }, [o.boost]);
  // the editor follows the page's rect (the window resized, the sidebar moved)
  useEffect(() => { if (o.boost === 'open') present('Boost', boost.current); }, [JSON.stringify(o.content)]);
  useEffect(() => { if (o.boost === 'closed') editor.current = null; }, [o.boost]);
  // the page tools: a surface with no panel says it is in with none
  const t = o.tools;
  const dock = useRef<HTMLDivElement>(null);
  const inWith = (surface: string, ...panels: HTMLElement[]) =>
    request<OverlayState>('overlay.open', { surface, panels: panels.map(p => ({ ...box(p), blur: 0 })) }).then(follow);
  useEffect(() => { if (t.shot === 'opening') inWith('ShotPicker'); }, [t.shot]);
  useEffect(() => { if (t.reader === 'open' && dock.current) inWith('ReaderDock', dock.current); }, [t.reader, JSON.stringify(t.prefs?.reader), JSON.stringify(t.page)]);
  // the find bar: the store forgets its row as it closes, so it leaves showing what it showed; it follows the page's rect
  const found = useRef(s.find), findBar = useRef<HTMLDivElement>(null);
  if (s.find) found.current = s.find;
  useEffect(() => { if (o.find === 'closed') found.current = null; }, [o.find]);
  useEffect(() => { if (o.find === 'open' && findBar.current) inWith('Find', findBar.current); }, [o.find, JSON.stringify(o.content)]);
  const tool = (tool: unknown) => request('store.dispatch', { action: { type: 'PageTool', tool } });
  const leaving = o.state === 'closing';
  const { x, y, width, height } = o.content;
  // a wrapper's place in TOP's stack: the highest of its surfaces' (surface.rs STACK, the host's `z`)
  const z = (...surfaces: string[]) => Math.max(0, ...surfaces.map(n => o.z?.[n] ?? 0));
  return <>
    <Stacked z={z('TabCard')}>
      <TabPeek s={s} phase={s.surfaces.TabCard} thumb={o.notices?.thumb ?? { row: -1, src: '' }} />
    </Stacked>
    <Stacked z={z('StatusBubble')}>
      <StatusBubble s={s} phase={s.surfaces.StatusBubble} page={o.notices?.status.box ?? null} mirrored={!!o.notices?.status.mirrored} />
    </Stacked>
    <Stacked z={z('SidebarButton')}>
      {o.button !== 'closed' && <SidebarButton leaving={o.button === 'closing'} panel={floatButton}
        onDone={() => o.button === 'closing' ? close('SidebarButton') : present('SidebarButton', floatButton.current)} />}
    </Stacked>
    <Stacked z={z('SidebarPeek')}>
      {(o.sidebarPeek === 'opening' || o.sidebarPeek === 'open') && <SidebarPeek store={store} panel={sidePeek} onIn={() => present('SidebarPeek', sidePeek.current)} />}
    </Stacked>
    <Stacked z={z('Boost')}>
      {o.boost !== 'closed' && editor.current && <BoostEditor store={store} draft={editor.current} content={o.content} leaving={o.boost === 'closing'} panel={boost}
        onDone={() => o.boost === 'closing' ? close('Boost') : present('Boost', boost.current)} />}
    </Stacked>
    <Stacked z={z('Find')}>
      {o.find !== 'closed' && found.current && <FindBar s={s} find={found.current} content={o.content} leaving={o.find === 'closing'} panel={findBar}
        onDone={() => o.find === 'closing' ? close('Find') : findBar.current && inWith('Find', findBar.current)} />}
    </Stacked>
    <Stacked z={z('SiteMenu')}>
      {o.site !== 'closed' && <SiteMenu store={store} anchor={o.anchor} leaving={o.site === 'closing'} panel={site}
        onDone={() => o.site === 'closing' ? close('SiteMenu') : present('SiteMenu', site.current)} />}
    </Stacked>
    <Stacked z={z('ReaderDock')}>
      {t.reader !== 'closed' && t.prefs && <ReaderDock prefs={t.prefs} page={t.page} leaving={t.reader === 'closing'} panel={dock}
        onClose={() => tool('Reader')} onDone={() => t.reader === 'closing' ? close('ReaderDock') : dock.current && inWith('ReaderDock', dock.current)} />}
    </Stacked>
    <Stacked z={z('ShotPicker')}>
      {t.shot !== 'closed' && <div onAnimationEnd={e => { if (t.shot === 'closing' && e.animationName === 'wb-fade-out') close('ShotPicker'); }}>
        <ShotOverlay pane={{ x: t.page.x, width: t.page.width }} leaving={t.shot === 'closing'}
          onPick={(a, b) => request('shot.pick', { a, b })} onCapture={full => tool({ Shot: full ? 'FullPage' : 'Visible' })}
          onCancel={() => tool('CancelShot')} />
      </div>}
    </Stacked>
    <Stacked z={z('VideoStrip')}>
      {o.strip !== 'closed' && v && stripUi && <VideoStrip key={v.tab} v={v} leaving={o.strip === 'closing'} strip={strip} tab={tab} speeds={speeds}
        onDone={() => o.strip === 'closing' ? close('VideoStrip') : present('VideoStrip', strip.current, tab.current, speeds.current)} />}
    </Stacked>
    <Stacked z={z('Extensions')}>
      {o.extensions !== 'closed' && <div class={extsGlass ? 'wb-native-glass' : ''}>
        <ExtensionsPopover anchor={o.anchor} leaving={o.extensions === 'closing'} panel={exts}
          onDone={() => o.extensions === 'closing' ? close('Extensions') : present('Extensions', exts.current)} />
      </div>}
    </Stacked>
    <Stacked z={z('Downloads')}>
      {o.downloads !== 'closed' && <div class={dlsGlass ? 'wb-native-glass' : ''} style={{ ['--tp-accent' as string]: current(store.state.value).sp.accent }}>
        <DownloadsPopover anchor={o.downloadsAnchor} leaving={o.downloads === 'closing'} panel={dls}
          onDone={() => o.downloads === 'closing' ? close('Downloads') : present('Downloads', dls.current)} />
      </div>}
    </Stacked>
    <Stacked z={z('Menu')}>
      {o.menu !== 'closed' && m && <div class={tabMenuGlass ? 'wb-native-glass' : ''}>
        <TabMenu key={JSON.stringify(m.target)} at={m.at} items={m.entries} open={m.open} list={m.list ?? null} root={root} panel={tabMenu} leaving={o.menu === 'closing'}
          onPick={index => act.pickMenu(s, index)} onSub={open => act.subMenu(s, open)}
          onDismiss={() => request<OverlayState>('overlay.close', { surface: 'Menu' }).then(follow)}
          onIn={panels => present('Menu', ...panels)} onDone={() => close('Menu')} />
      </div>}
    </Stacked>
    <Stacked z={z('Spaces')}>
      {o.spaces !== 'closed' && <div class={menuGlass ? 'wb-native-glass' : ''}>
        <SpacesMenu store={store} anchor={o.anchor} leaving={o.spaces === 'closing'} panel={menu}
          onDone={() => o.spaces === 'closing' ? request<OverlayState>('overlay.close', { surface: 'Spaces', done: true }).then(follow) : present('Spaces', menu.current)} />
      </div>}
    </Stacked>
    <Stacked z={z(...([['Peek', o.peek], ['CommandBar', o.state], ['Sheet', o.sheet]] as const).filter(([, p]) => p !== 'closed').map(([n]) => n))}>
      {(o.state !== 'closed' || o.peek !== 'closed' || o.sheet !== 'closed') && <div class={`wb-page${glassOn ? ' wb-native-glass' : ''}`} style={{ left: x, top: y, width, height }}>
      {o.peek !== 'closed' && <Glance store={store} leaving={o.peek === 'closing'} onState={follow} />}
      {o.state !== 'closed' && <CommandBar key={o.n} store={store} command={o.command} leaving={leaving} bar={bar} content={o.content}
        onDone={() => leaving ? request('overlay.close', { done: true }) : present('CommandBar', bar.current)} />}
      {o.sheet !== 'closed' && o.ask && <div style={{ ['--tp-accent' as string]: current(store.state.value).sp.accent }}>
        <Sheet key={o.ask.ask} ask={o.ask} leaving={o.sheet === 'closing'} panel={sheet}
          onDone={() => request<OverlayState>(o.sheet === 'closing' ? 'overlay.close' : 'overlay.open',
            o.sheet === 'closing' ? { surface: 'Sheet', done: true } : { surface: 'Sheet', panels: sheet.current ? [box(sheet.current)] : [] }).then(follow)} />
      </div>}
      </div>}
    </Stacked>
    <Stacked z={z('Tooltip')}>
      <Tooltip s={s} phase={s.surfaces.Tooltip} />
    </Stacked>
    <Stacked z={z('Toast')}>
      <Toast s={s} phase={s.surfaces.Toast} page={o.content} />
    </Stacked>
    <Stacked z={z('Permission')}>
      <PermissionPrompt s={s} phase={s.surfaces.Permission} icon={o.siteIcon ?? null} page={o.content} />
    </Stacked>
    <Stacked z={z('Autoscroll')}>
      <AutoscrollCursor s={s} />
    </Stacked>
    <Stacked z={z('TabDrag')}>
      <TabDragGhost s={s} content={o.content} />
    </Stacked>
    <Stacked z={z('Autofill')}>
      <PasswordDropdown s={s} />
    </Stacked>
    <Stacked z={z('PasswordChip')}>
      {s.surfaces.PasswordChip && <PasswordChip s={s} page={t.page.width ? t.page : o.content} />}
    </Stacked>
    <Stacked z={z('PasswordPrompt')}>
      <PasswordPrompt s={s} page={t.page.width ? t.page : o.content} />
    </Stacked>
  </>;
}

/** One surface (or the page's three) at its place in TOP's stack, the store's (surface.rs STACK): a full-window layer
 *  that takes no pointer itself, so a toast stays under a menu and the reader's dock whatever order they render in. */
function Stacked({ z, children }: { z: number; children: ComponentChildren }) {
  return <div class="wb-z" style={{ zIndex: z }}>{children}</div>;
}

/** The reader's controls at the page's foot (no design: placed as the video controls' strip is); a change writes the
 *  page tools' settings with it (SetPageTools: the store refuses a size out of range). */
function ReaderDock({ prefs, page, leaving, panel, onClose, onDone }: {
  prefs: PageToolPrefs; page: Rect; leaving: boolean; panel: { current: HTMLDivElement | null }; onClose(): void; onDone(): void;
}) {
  const entered = useEntered();
  useGone(panel, leaving, onDone);
  const set = (key: string, value: string) => {
    const field = key.replace(/^reader\./, '');
    const reader = { ...prefs.reader, [field]: field === 'size' ? Number(value) : value };
    request('store.dispatch', { action: { type: 'SetPageTools', pagetools: { ...prefs, reader } } });
  };
  return <div ref={panel} class={`wb-rdock-at${entered && !leaving ? ' shown' : ''}`} style={{ left: page.x + page.width / 2, top: page.y + page.height - 64 }}
    onTransitionEnd={e => { if (e.target === e.currentTarget && e.propertyName === 'opacity') onDone(); }}>
    <ReaderControls prefs={prefs.reader} onSetting={set} onClose={onClose} />
  </div>;
}

const host = document.body;
host.className = 'wb wb-host wb-top';
host.style.cssText = tokenCss();
render(<Overlay />, host);
squeeze(host);
