// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/model.ts. Part of wubble, GPL-3.0-only.
//
// Changed: the store is wubble-core's, in the host (Rust; //wubble/store.h). Its state comes as the host's `state`
// event and every change is one of its actions (store.dispatch), keyed by row ids; the result comes back as the next
// `state`. Here is the design's shape as a view of it: Spaces with their pinned tree (folders), their unpinned rows and
// their container's essentials, each row joined with what only Chrome knows of its tab (favicon, loading, history:
// the host's `tabs` event). TS keeps nothing of its own: hover, drags and carets live in the components.
// Here too: the window's surface phases (the store's, surface.rs: BOTTOM's switcher shows whether the Spaces popup is
// open). Not here: what opened the command bar (the host carries it) and the window mode
// (the window manager owns it: window.command). A split group is the store's (rows, not tabs; its stops as fractions).
// Left out until their pieces land: Undo, the Source panel and the film strength. wubble's own pages (the start page,
// Settings) are the design's wubble:// pages: PAGES.
/**
 * The browser's state: Spaces, their rows and the sidebar, derived from the store.
 * `store.state` (a computed signal), `store.get()`.
 */
import { computed, signal } from '@preact/signals';
import { request, watch } from '../bridge';
import { appearance } from '../core/physics';
import { spaces as SPACES } from '../core/tokens';
import type { Autofill } from './autofill';
import type { Pointer } from './autoscroll';
import type { Finding } from './find-bar';
import type { BoostDraft } from './boost-panel';
import type { Drag } from './tab-drag';
import type { Indicator, Prompting } from './prompt';
import type { ThemeEdit } from './space-edit';

/* wubble-core's state as serde writes it (crates/wubble-core/src/state.rs), the parts the shell reads. */
export type Node = { Row: number } | { Folder: number };
export type Place = { Pinned: number } | { Tabs: number } | { Folder: number } | { Essentials: string };
interface Page { url: string; title: string }
/** The colour editor's harmonies (wubble-core palette.rs Harmony). */
export const HARMONIES = ['Single', 'Analogous', 'Complementary', 'Three'] as const;
/** A Space's look (state.rs Theme): its colours dark (the shell's) and light, how strongly the tint shows and the
 *  liquid's strength from it, its grain, and the editor's palette (palette.rs Palette) with its field's handles. */
export interface Theme {
  accent: string; dye: string[]; light: { accent: string; dye: string[] };
  intensity: number; strength: number; grain: number;
  palette: { hue: number; radius: number; saturation: number; harmony: typeof HARMONIES[number] } | null;
  handles: { x: number; y: number; colour: string }[];
}
interface CoreSpace {
  id: number; name: string; icon: string; theme: Theme; container: string; agent?: boolean;
  pinned: Node[]; tabs: Node[]; active: number | null; split: { rows: number[]; stops: number[] } | null;
}
interface CoreState {
  saved: {
    spaces: CoreSpace[]; rows: Record<string, Page>;
    folders: Record<string, { name: string; collapsed: boolean; children: Node[] }>;
    essentials: Record<string, Node[]>; sidebar: { mode: 'Extended' | 'Rail' | 'Hidden'; width: number };
    appearance: Appearance; closed?: { row: number | null; page: Page }[];
    boosts: CoreBoost[]; boosting: boolean;
    pagetools: PageToolPrefs;
    /** prefs.rs BrowsePrefs: only what the windows read */
    browse?: { full_urls: boolean };
    devtools_width: number;
  };
  session: {
    windows: Record<string, number>; tabs: Record<string, { holder: 'Peek' | 'LittleWindow' | { Row: number }; window: number; page: Page }>;
    surfaces: Record<string, Surfaces>;
    /** each window's middle-click autoscroll while it runs (autoscroll.rs Pointer) */
    autoscroll?: Record<string, Pointer>;
    /** each window's extension side panel while Chrome shows one (extpanel.rs ExtPanel) */
    panels?: Record<string, { id: string; name: string; width: number }>;
    /** the tabs whose DevTools Chrome docks in the window's pane (devtools.rs) */
    devtools?: number[];
    /** each window's password dropdown and save prompt (autofill.rs Autofill) */
    autofill?: Record<string, Autofill>;
    /** each window's open tab menu (tabmenu.rs Menu) and the folder it renames */
    menus: Record<string, Menu>; renaming: Record<string, number>;
    notices?: Record<string, { [K in keyof Notices]: { of: Notices[K] } }>;
    touch?: boolean;
    /* Boosts (boosting.rs), by window */
    editors: Record<string, { tab: number; draft: CoreBoost; zapping: boolean; site_ok: boolean }>;
    site: Record<string, { boosts: number[]; boostable: boolean; theme?: PageToolPrefs['theme'] | null }>;
    /** each tab's reader mode (reader.rs Reader, as serde writes it: {Off: {readerable}}, {On: {back}}, ...) */
    pagetools?: { readers: Record<string, Record<string, unknown>>; finds?: Record<string, Finding> };
    /** each window's drag of a row out of its tab list (tabdrag.rs Drag) */
    drags?: Record<string, Drag>;
    /** each web page's own colour while Settings shows it around the page (theme.rs page_colour) */
    page_colours?: Record<string, string>;
    /* permission prompts and the location bar's icons (prompts.rs): each window's prompt, each tab's icons */
    prompting?: Record<string, Prompting>; indicators?: Record<string, Indicator[]>;
    /** where each window's command bar has its field (startbar.rs Placement), and each start page's search capsule */
    bars?: Record<string, 'Overlay' | { InPage: number }>; capsules?: Record<string, Rect4>;
    /** who draws the windows' traffic lights (state.rs Lights) */
    lights?: Lights;
  };
  /** each row's marks (//wubble/bridge.rs state_json, tabmarks.rs): an agent drives it; its sound badge and what a
   *  press on it does */
  marks: Record<string, Marks>;
  /** a private window's store (state.rs State::private, private.rs) */
  private?: boolean;
}
export interface Marks { agent: boolean; sound: 'Playing' | 'Muted' | null; label: string | null }
/** A context menu, as the store opened it (tabmenu.rs Menu): a row's, a folder's or Chrome's (//wubble/menus.cc); where,
 *  its entries (`run` is the store's, 'Sub' a submenu's row and 'Separator' a divider; the shell picks by index,
 *  MenuPick), each under its submenu's row (`parent`), and the submenus shown (`open`, MenuSub). */
export interface Menu {
  target: { Row: number } | { Folder: number } | { Chrome: number } | { History: number }; at: { x: number; y: number };
  entries: { label: string; icon: string; danger: boolean; run: unknown; disabled?: boolean; parent?: number | null; key?: string }[];
  open?: number[];
  /** a page's `<select>` list (tabmenu.rs List): `at` is its field's bottom-left corner; the field's top edge and width,
   *  and the entry of the option it holds */
  list?: { top: number; width: number; chosen: number | null } | null;
}

/** A box in the window, CSS px (wubble-core video.rs Rect). */
export interface Rect4 { x: number; y: number; w: number; h: number }
/** What each of the window's notices shows, its key with it (wubble-core notices.rs Notices, each one's `of`); whether
 *  it shows is its surface's phase (TabCard, Tooltip, StatusBubble, Toast). */
export interface Notices {
  card: { key: number; at: Rect4 };
  /** a shell element's hint, centred under its box, or a page's `title` by the pointer, inside the page's box
   *  (notices.rs Tip) */
  tip: { text: string; keys: string; at: { Under: Rect4 } | { Pointer: { x: number; y: number; page: Rect4 } } };
  status: { tab: number; host: string; rest: string };
  toast: { id: number; text: string; button: { label: string } | null; alt?: { label: string } | null; sticky: boolean };
}
/** A Boost as the store keeps it (boost.rs Boost). */
interface CoreBoost {
  id: number; name: string; site: string; css: string; js: string; js_at: 'start' | 'end';
  tint: { rgb: number; strength: number } | null; font: string | null; enabled: boolean; order: number;
}

/** The page tools' settings (pagetools.rs PageToolPrefs, as serde writes them). */
export interface PageToolPrefs {
  reader: { size: number; width: string; font: string; theme: string; detect: boolean };
  hints: string; shot: 'both' | 'file' | 'clipboard'; theme: 'auto' | 'dark' | 'light';
}
/** The selected page's reader mode, as the address pill's book shows it: none (no article found), available, on. */
export type ReaderMode = 'none' | 'available' | 'on';

/** A window's surfaces that are not closed, by name (surface.rs Surface, Phase). */
export type Surfaces = Partial<Record<string, 'Opening' | 'Open' | 'Closing'>>;

/** How the shell moves (state.rs Appearance; wubble's settings page, Appearance). */
export interface Appearance {
  breathe: boolean; calm: boolean; touch: 'Auto' | 'Touch' | 'Mouse';
  /** what pages are told: the device's, light or dark (state.rs Scheme); the shell stays dark */
  scheme: 'System' | 'Light' | 'Dark';
  /** text selected in pages takes the Space's accent; the page's own colour rings it */
  selection_tint: boolean; page_colour: boolean;
}

/** What only Chrome knows of a tab, by its id (the host's `tabs` event). `favicon` is a PNG data: URL, or empty. */
interface ChromeTab {
  id: number; loading: boolean; audible: boolean; favicon: string; back: boolean; forward: boolean; bookmarked: boolean;
  /** its video is in Chrome's picture in picture; its media plays (Chrome's media session) */
  pip: boolean; playing: boolean;
}
/** The tab of this window whose video is in picture in picture (the sidebar's card), and its row, if any. */
export interface PipTab { tab: number; row: number | null; title: string; favicon: string; playing: boolean }

/** A sidebar row: its page (its tab's, else the one it opens) and, while it has a tab (`live`), the tab's state. */
export interface Tab {
  id: number; title: string; url: string; live: boolean; favicon: string; loading: boolean; audible: boolean;
  /** whether the tab can go back, forward */
  back: boolean; forward: boolean;
  /** the page is one of Chrome's bookmarks */
  bookmarked: boolean;
  marks: Marks | null;
}
/** A line of a Space's list: a row or a folder, where the store has it (for Move) and how deep it is. A folder's `tabs`
 *  are the rows under it, open or not, top to bottom (its favicons). */
export type Item = { place: Place; index: number; depth: number; pinned: boolean }
  & ({ kind: 'row'; tab: Tab } | { kind: 'folder'; id: number; name: string; collapsed: boolean; tabs: Tab[] });
/** The design's SplitGroup: the rows side by side, left to right, and where the seams rest (fractions of the width). */
export interface SplitGroup { ids: number[]; stops: number[] }
export interface Space {
  id: number; name: string; icon: string; accent: string; dye: readonly string[]; container: string;
  /** its whole look (the colour editor's) */
  theme: Theme;
  /** an agent session made it (it has the dustbin in the Spaces popup) */
  agent: boolean;
  /** the pinned tree (open folders' rows under them), then the unpinned rows */
  items: Item[];
  essentials: Tab[];
  /** the selected row, and its tab wherever it is (in a collapsed folder too) */
  active: number | null;
  selected: Tab | null;
  split: SplitGroup | null;
}
export type SidebarMode = 'extended' | 'rail' | 'hidden';

/** What opened the command bar: 'new' opens the pick in a new tab, 'here' in this one, 'split' beside it (the bar's
 *  "Open beside…"); `from` is where it grows out of; `q` seeds the field (typing on the start page opens the bar with
 *  what you typed). */
export interface Command { mode: 'new' | 'here' | 'split' | 'tabs'; from?: { x: number; y: number }; q?: string }
/** The bar's modes as the store's (action.rs OpenMode): tab search (`tabs`) opens here. */
export const OPEN = { here: 'Here', new: 'NewTab', split: 'Beside', tabs: 'Here' } as const satisfies Record<Command['mode'], string>;

export interface State {
  /** the store's id of this window */
  window: number;
  /** a little window's page (its tab, in this window), else null */
  little: Tab | null;
  spaces: Space[];
  /** the Space this window shows */
  space: number;
  sidebar: SidebarMode;
  /** extended width, px */
  width: number;
  appearance: Appearance;
  /** Settings > Always show full URLs: the address field shows the scheme, the whole host and the path */
  fullUrls: boolean;
  surfaces: Surfaces;
  /** this window's middle-click autoscroll while it runs (Surface::Autoscroll), else null */
  autoscroll: Pointer | null;
  /** this window's pane, else null: the docked DevTools of the page it shows (devtools.rs), or else its extension side
   *  panel while Chrome shows one (extpanel.rs) */
  panel: Pane | null;
  /** this window's password dropdown and save prompt (Surface::Autofill, PasswordPrompt) */
  autofill: Autofill;
  /** this window's video in picture in picture, else null */
  pip: PipTab | null;
  /** this window's tab menu while the store has it open, and the folder whose name is being edited */
  menu: Menu | null; renaming: number | null;
  /** what this window's notices show (notices.tsx), until the first */
  notices: { [K in keyof Notices]: { of: Notices[K] } } | null;
  /** the chrome is touch-sized (rows size.rowTall, 43 px: the store's, from Settings and the pointer last used) */
  touch: boolean;
  /** this window's Boost editor (Surface::Boost), else null */
  editor: BoostDraft | null;
  /** what this window's site menu lists while it is not closed (Surface::SiteMenu): the page's Boosts, whether the
   *  page can have one, and whether Boosts apply at all (Settings) */
  site: { boosts: { id: number; name: string; enabled: boolean }[]; boostable: boolean; boosting: boolean; theme: PageToolPrefs['theme'] | null } | null;
  /** the selected page's reader mode */
  reader: ReaderMode;
  /** the recently closed tabs, newest first (state.rs Closed): the command bar offers them back */
  closed: { row: number; page: Page }[];
  /** this window's find bar while the store has it (Surface::Find), else null */
  find: Finding | null;
  /** this window's drag of a row out of its tab list (tab-drag.tsx), else null */
  drag: Drag | null;
  /** this window's permission prompt (loud: TOP's prompt; quiet: the address field's badge), else null */
  prompt: Prompting | null;
  /** the selected page's location bar icons (the address field's badges) */
  indicators: Indicator[];
  /** the selected page's own colour, around it (Settings > Appearance), else null */
  pageColour: string | null;
  /** a private window (an incognito profile's store): 0.6.6's tint and Private chip, no Space switcher */
  private?: boolean;
  /** the start page's search capsule (window px) this window's command bar has its field in (startbar.rs
   *  Placement::InPage), else null: the bar is the overlay */
  inPage?: Rect4 | null;
  /** who draws the traffic lights: the system's own stand in their box on macOS (state.rs Lights); Drawn before the
   *  store's first state */
  lights?: Lights;
}
/** Who draws a window's traffic lights (state.rs Lights). */
export type Lights = 'Drawn' | 'Native';

/** Before the store's first state: the design's first Space, empty. */
/** What the window's pane shows (ext-panel.tsx PANES). */
export interface Pane { kind: 'extension' | 'devtools'; id: string; name: string; width: number }

const NO_AUTOFILL: Autofill = { dropdown: null, sub: null, in_sub: false, prompt: null };
const FIRST: Theme = { accent: SPACES[0].accent, dye: SPACES[0].dye, light: { accent: SPACES[0].accent, dye: SPACES[0].dye }, intensity: 0.5, strength: 1, grain: 0, palette: null, handles: [] };
const EMPTY: Space = { id: 0, name: SPACES[0].name, icon: SPACES[0].id, accent: SPACES[0].accent, dye: SPACES[0].dye, theme: FIRST, container: '', agent: false, items: [], essentials: [], active: null, selected: null, split: null };

function view(window: number, core: CoreState | null, chrome: ChromeTab[]): State {
  if (!core) return { window, little: null, spaces: [EMPTY], space: 0, sidebar: 'extended', width: 252, appearance: { ...appearance, touch: 'Auto', scheme: 'System', selection_tint: true, page_colour: false }, fullUrls: false, surfaces: {}, autoscroll: null, panel: null, autofill: NO_AUTOFILL, pip: null, menu: null, renaming: null, notices: null, touch: false, editor: null, site: null, reader: 'none', closed: [], find: null, drag: null, prompt: null, indicators: [], pageColour: null };
  const { saved, session } = core;
  const tabOf = new Map<number, string>();
  for (const [id, t] of Object.entries(session.tabs)) if (typeof t.holder === 'object') tabOf.set(t.holder.Row, id);
  const info = new Map(chrome.map(t => [String(t.id), t]));
  /** `page` as row (or tab) `id` shows it, with what Chrome knows of its tab, if it has one. */
  const tabView = (id: number, tab: string | undefined, page: Page): Tab => {
    const c = tab ? info.get(tab) : undefined;
    return { id, title: page.title, url: page.url, live: !!tab, favicon: c?.favicon ?? '', loading: !!c?.loading, audible: !!c?.audible, back: !!c?.back, forward: !!c?.forward, bookmarked: !!c?.bookmarked, marks: core.marks?.[id] ?? null };
  };
  const row = (id: number): Tab => {
    const tab = tabOf.get(id);
    return tabView(id, tab, tab ? session.tabs[tab].page : saved.rows[id] ?? { url: '', title: '' });
  };
  const under = (nodes: Node[]): Tab[] => nodes.flatMap(n => 'Row' in n ? [row(n.Row)] : under(saved.folders[n.Folder]?.children ?? []));
  const flat = (nodes: Node[], place: Place, depth: number, pinned: boolean): Item[] => nodes.flatMap((n, index): Item[] => {
    const at = { place, index, depth, pinned };
    if ('Row' in n) return [{ ...at, kind: 'row', tab: row(n.Row) }];
    const f = saved.folders[n.Folder];
    if (!f) return [];
    const inside = f.collapsed ? [] : flat(f.children, { Folder: n.Folder }, depth + 1, pinned);
    return [{ ...at, kind: 'folder', id: n.Folder, name: f.name, collapsed: f.collapsed, tabs: under(f.children) }, ...inside];
  });
  const spaces = saved.spaces.map((sp): Space => ({
    id: sp.id, name: sp.name, icon: sp.icon, accent: sp.theme.accent, dye: sp.theme.dye, theme: sp.theme, container: sp.container, agent: !!sp.agent, active: sp.active,
    selected: sp.active !== null ? row(sp.active) : null,
    split: sp.split && { ids: sp.split.rows, stops: sp.split.stops },
    items: [...flat(sp.pinned, { Pinned: sp.id }, 0, true), ...flat(sp.tabs, { Tabs: sp.id }, 0, false)],
    essentials: (saved.essentials[sp.container] ?? []).flatMap(n => 'Row' in n ? [row(n.Row)] : []),
  }));
  const shown = session.windows[window];
  const inPip = chrome.find(t => t.pip && session.tabs[t.id]?.window === window);
  const pipTab = inPip && session.tabs[inPip.id];
  const pip = pipTab ? {
    tab: inPip.id, row: typeof pipTab.holder === 'object' ? pipTab.holder.Row : null, title: pipTab.page.title, favicon: inPip.favicon, playing: inPip.playing,
  } : null;
  const [little] = Object.entries(session.tabs).filter(([, t]) => t.holder === 'LittleWindow' && t.window === window);
  // reader.rs Reader: on while On or leaving; available when the probe found an article
  const active = spaces[Math.max(0, spaces.findIndex(s => s.id === shown))]?.active;
  const mode = active != null ? session.pagetools?.readers[tabOf.get(active) ?? ''] : undefined;
  const reader: ReaderMode = mode && ('On' in mode || 'Leaving' in mode) ? 'on'
    : (mode?.Off as { readerable?: boolean } | undefined)?.readerable ? 'available' : 'none';
  // the pane: the shown page's docked DevTools before the window's extension panel
  const ext = session.panels?.[window];
  const bar = session.bars?.[window];
  const panel: Pane | null = active != null && session.devtools?.includes(Number(tabOf.get(active)))
    ? { kind: 'devtools', id: '', name: 'DevTools', width: saved.devtools_width }
    : ext ? { kind: 'extension', ...ext } : null;
  return {
    window, spaces, little: little ? tabView(Number(little[0]), little[0], little[1].page) : null, space: Math.max(0, spaces.findIndex(s => s.id === shown)),
    sidebar: saved.sidebar.mode.toLowerCase() as SidebarMode, width: saved.sidebar.width, appearance: saved.appearance, fullUrls: !!saved.browse?.full_urls,
    surfaces: session.surfaces[window] ?? {}, autoscroll: session.autoscroll?.[window] ?? null, panel, autofill: session.autofill?.[window] ?? NO_AUTOFILL, pip, menu: session.menus?.[window] ?? null, renaming: session.renaming?.[window] ?? null,
    notices: session.notices?.[window] ?? null, touch: !!session.touch, ...boosts(window, core), reader,
    closed: (saved.closed ?? []).flatMap(c => c.row === null ? [] : [{ row: c.row, page: c.page }]).reverse(),
    find: session.pagetools?.finds?.[window] ?? null,
    drag: session.drags?.[window] ?? null,
    prompt: session.prompting?.[window] ?? null, indicators: session.indicators?.[tabOf.get(active ?? -1) ?? ''] ?? [],
    pageColour: session.page_colours?.[tabOf.get(active ?? -1) ?? ''] ?? null,
    private: core.private,
    inPage: bar && bar !== 'Overlay' ? session.capsules?.[bar.InPage] ?? null : null,
    lights: session.lights,
  };
}

/** The window's Boost editor, site menu and skip notice (boosting.rs Session::editors, site, notices). */
function boosts(window: number, { saved, session }: CoreState): Pick<State, 'editor' | 'site'> {
  const e = session.editors?.[window], rows = session.site?.[window];
  const editor: BoostDraft | null = e ? {
    isNew: e.draft.id === 0, name: e.draft.name, site: e.draft.site, css: e.draft.css, js: e.draft.js, jsAt: e.draft.js_at,
    tint: e.draft.tint, font: e.draft.font ?? '', enabled: e.draft.enabled, zapping: e.zapping,
    error: e.site_ok ? '' : 'Not a site: example.com, *.example.com or https://example.com/docs/*',
  } : null;
  const byId = new Map((saved.boosts ?? []).map(b => [b.id, b]));
  const site = rows ? {
    boosts: rows.boosts.flatMap(id => { const b = byId.get(id); return b ? [{ id, name: b.name || b.site, enabled: b.enabled }] : []; }),
    boostable: rows.boostable, boosting: saved.boosting, theme: rows.theme ?? null,
  } : null;
  return { editor, site };
}

/** The store's state, joined with Chrome's tabs: now, and again on every `state` and `tabs` event. */
export function createStore() {
  const core = signal<{ window: number; state: CoreState | null }>({ window: 0, state: null });
  const chrome = signal<ChromeTab[]>([]);
  const state = computed(() => view(core.value.window, core.value.state, chrome.value));
  watch<typeof core.value>('store.state', 'state', next => {
    core.value = next;
    if (next.state) Object.assign(appearance, next.state.saved.appearance);
  });
  watch<ChromeTab[]>('tabs.list', 'tabs', next => { chrome.value = next; });
  return { state, get: () => state.value };
}
export type Store = ReturnType<typeof createStore>;

/** Is the selected row part of the Space's split? Then the web view shows the whole group (the design's splitShown). */
export const splitShown = (sp: Space) => !!sp.split && sp.active !== null && sp.split.ids.includes(sp.active);

export const current = (s: State) => {
  const sp = s.spaces[s.space];
  return { sp, tab: sp.selected ?? undefined };
};

/** wubble's own pages, the design's wubble:// pages (its PAGE_TITLES and their tab icons): the start page, which is
 *  Chrome's new tab page (chrome://newtab, as a new row has it until it loads, opens chrome://wubble-start), Settings
 *  (chrome://wubble-settings), and 0.6.6's list pages (tag v0.6.6, core pages.rs PAGE_LINKS), each on its own host,
 *  where Chrome's own history, bookmarks, downloads and passwords pages forward (//wubble/webui.cc TakeOver).
 *  //wubble/pages.h serves them. */
export type PageId = 'start' | 'settings' | 'history' | 'bookmarks' | 'downloads' | 'passwords' | 'archive' | 'tasks' | 'agent';
export const PAGE_TITLES: Record<PageId, string> = {
  start: 'Start page', settings: 'Settings', history: 'History', bookmarks: 'Bookmarks', downloads: 'Downloads', passwords: 'Passwords',
  archive: 'Archive', tasks: 'Task manager', agent: 'Agent activity',
};
/** Where each opens. */
export const PAGE_URLS: Record<PageId, string> = {
  start: 'chrome://newtab/', settings: 'chrome://wubble-settings/', history: 'chrome://wubble-history/', bookmarks: 'chrome://wubble-bookmarks/',
  downloads: 'chrome://wubble-downloads/', passwords: 'chrome://wubble-passwords/', archive: 'chrome://wubble-archive/', tasks: 'chrome://wubble-tasks/',
  agent: 'chrome://wubble-agent/',
};
/** The pages Settings links to, in 0.6.6's nav order (PAGE_LINKS), with its notes. */
export const PAGE_LINKS: { id: PageId; note: string; find: string }[] = [
  { id: 'history', note: 'Pages you visited, by day', find: 'visited recent browsing' },
  { id: 'bookmarks', note: 'Saved pages and their folders', find: 'favourites favorites saved pages folders' },
  { id: 'downloads', note: 'Files you downloaded', find: 'files' },
  { id: 'passwords', note: 'Saved sign-ins', find: 'logins sign-ins accounts credentials' },
  { id: 'archive', note: 'Tabs put away after a while unvisited', find: 'archived old tabs closed tabs' },
  { id: 'tasks', note: 'Tabs and processes, their memory and CPU', find: 'tasks tabs memory cpu processes' },
  { id: 'agent', note: 'What agent sessions did in Wubble', find: 'agents mcp sessions log ai' },
];
const PAGE_ORIGINS: Record<string, PageId> = {
  'chrome://newtab': 'start', 'chrome://wubble-start': 'start',
  ...Object.fromEntries(Object.entries(PAGE_URLS).map(([id, url]) => [url.slice(0, -1), id as PageId])),
};
/** The page of ours `url` is, if it is one. */
export function pageOf(url: string): PageId | undefined {
  const u = URL.parse(url);
  return u ? PAGE_ORIGINS[`${u.protocol}//${u.host}`] : undefined;
}

/** The address as the design shows it (chrome.tsx addressOf): the host without www and the path; our pages as `wubble` +
 *  `://start`; other schemes as `file` + `:///…`, Chrome's pages by the scheme they show as (wubble-scheme.patch):
 *  `wubble` + `://history`. */
export const addressOf = (s: State) => address(current(s).tab?.url ?? '', s.fullUrls);

/** `full`: Settings' Always show full URLs, an http(s) page as its scheme, host (www and port kept) and whole path. */
export function address(href: string, full = false) {
  const url = URL.parse(href), page = pageOf(href);
  if (!url) return { host: '', path: '' };
  if (page) return { host: 'wubble', path: `://${page}` };
  if (full && (url.protocol === 'http:' || url.protocol === 'https:')) {
    return { host: `${url.protocol}//${url.host}`, path: `${url.pathname === '/' ? '' : url.pathname}${url.search}${url.hash}` };
  }
  if (url.protocol === 'http:' || url.protocol === 'https:') {
    return { host: url.hostname.replace(/^www\./, ''), path: url.pathname !== '/' ? url.pathname : '' };
  }
  const scheme = url.protocol === 'chrome:' ? 'wubble' : url.protocol.slice(0, -1);
  return { host: scheme, path: url.href.slice(url.protocol.length - 1).replace(/\/$/, '') };
}

export const dispatch = (action: object) => request('store.dispatch', { action });
const nodeOf = (item: Item): Node => item.kind === 'row' ? { Row: item.tab.id } : { Folder: item.id };
const move = (node: Node, to: Place, index: number) => dispatch({ type: 'Move', node, to, index });
/** Past the end of any list: the store puts it last. */
const END = 1e6;

/* Actions: each is the store's (crates/wubble-core/src/action.rs), which behaves like the design (closing selects the
   row below, closing the last opens a start page) and asks Chrome for what it needs. */
/** The store's actions for the window's pane, by what it shows (extpanel.rs, devtools.rs). */
const PANE: Record<Pane['kind'], { width(window: number, width: number): object; close(window: number): object }> = {
  extension: {
    width: (window, width) => ({ type: 'SetExtPanelWidth', window, width }),
    close: window => ({ type: 'CloseExtPanel', window }),
  },
  devtools: {
    width: (window, width) => ({ type: 'DockPane', window, event: { Width: width } }),
    close: window => ({ type: 'DockPane', window, event: 'Close' }),
  },
};

export const act = {
  pick: (s: State, row: number) => dispatch({ type: 'Activate', window: s.window, row }),
  close: (row: number) => dispatch({ type: 'Close', row }),
  toggle: (folder: number) => dispatch({ type: 'ToggleFolder', folder }),
  /** A dragged line dropped on `target`'s slot: after it when it came from above (into it, when it's an open folder). */
  drop(item: Item, target: Item, down: boolean) {
    const itself = item.kind === 'folder' && target.kind === 'folder' && item.id === target.id;
    if (down && target.kind === 'folder' && !target.collapsed && !itself) return move(nodeOf(item), { Folder: target.id }, 0);
    const same = JSON.stringify(item.place) === JSON.stringify(target.place);
    return move(nodeOf(item), target.place, same ? target.index : target.index + (down ? 1 : 0));
  },
  /** A dragged line dropped onto `target` (not between lines): the store makes a folder of two rows, or files the line
   *  in a folder (DropOnto). */
  dropOnto: (s: State, item: Item, target: Item) => dispatch({ type: 'DropOnto', window: s.window, node: nodeOf(item), onto: nodeOf(target) }),
  space: (s: State, i: number) => dispatch({ type: 'ActivateSpace', window: s.window, space: s.spaces[i].id }),
  /** A new Space, entered; the store names and dresses it. */
  newSpace(s: State) {
    return dispatch({ type: 'CreateSpace', window: s.window });
  },
  /** A Space's menu: rename, icon, its look (the store derives the dyes: theme.rs Edit), delete with its tabs (the store
   *  keeps the last). */
  spaceOps: (id: number) => ({
    rename: (name: string) => dispatch({ type: 'RenameSpace', space: id, name }),
    icon: (icon: string) => dispatch({ type: 'SetSpaceIcon', space: id, icon }),
    edit: (edit: ThemeEdit) => dispatch({ type: 'EditSpaceTheme', space: id, edit }),
    remove: () => dispatch({ type: 'DeleteSpace', space: id }),
  }),
  /** The selected row to the end of the pinned list, or back to the top of the unpinned rows. */
  pin(s: State) {
    const { sp } = current(s);
    const item = sp.items.find(i => i.kind === 'row' && i.tab.id === sp.active);
    if (item) return item.pinned ? move(nodeOf(item), { Tabs: sp.id }, 0) : move(nodeOf(item), { Pinned: sp.id }, END);
  },
  essential(s: State) {
    const { sp } = current(s);
    if (sp.active !== null) return move({ Row: sp.active }, { Essentials: sp.container }, END);
  },
  newFolder: (s: State) => dispatch({ type: 'Shortcut', window: s.window, shortcut: 'NewFolder' }),
  /** the selected page's address on the clipboard, with the store's toast (Ctrl+Shift+C's, reduce.rs Shortcut::CopyUrl) */
  copyLink: (s: State) => dispatch({ type: 'Shortcut', window: s.window, shortcut: 'CopyUrl' }),
  /* the design's split actions, the store's */
  splitWith: (s: State, row: number) => dispatch({ type: 'SplitWith', window: s.window, row }),
  splitNext: (s: State) => dispatch({ type: 'SplitNext', window: s.window }),
  unsplit: (s: State, row: number) => dispatch({ type: 'Unsplit', window: s.window, row }),
  stops: (s: State, stops: number[]) => dispatch({ type: 'SetSplitStops', window: s.window, stops }),
  /* the pane's seam and close button, by what it shows: the store drops the row and Chrome closes it */
  panelWidth: (s: State, width: number) => s.panel && dispatch(PANE[s.panel.kind].width(s.window, width)),
  closePanel: (s: State) => s.panel && dispatch(PANE[s.panel.kind].close(s.window)),
  /* the DevTools pane's undock button: Chrome's own DevTools window takes it */
  undock: (s: State) => dispatch({ type: 'DockPane', window: s.window, event: 'Undock' }),
  /* the peek over this window: into a row, or a row beside the page it was opened over */
  expandPeek: (s: State, beside: boolean) => dispatch({ type: 'ExpandPeek', window: s.window, beside }),
  /** A little window's page into the window last active (the design's "open in wubble"). */
  adopt: () => request('little.adopt'),
  sidebar: (mode: SidebarMode) => dispatch({ type: 'SetSidebarMode', mode: mode[0].toUpperCase() + mode.slice(1) }),
  /** The extended sidebar's width, px (the seam's release, its keys); the store takes whole px). */
  sidebarWidth: (width: number) => dispatch({ type: 'SetSidebarWidth', width: Math.round(width) }),
  /** Typed text: an address, or a search with the default engine (the host decides), in the bar's mode. */
  open: (url: string, mode: Command['mode']) => request('tab.navigate', { url, mode: OPEN[mode] }),
  /** Settings is one tab, like a real browser: go to it if it's open, otherwise open it. */
  openSettings(s: State) {
    const row = current(s).sp.items.find(i => i.kind === 'row' && pageOf(i.tab.url) === 'settings');
    return row?.kind === 'row' ? act.pick(s, row.tab.id) : act.open(PAGE_URLS.settings, 'new');
  },
  /** The row's or folder's menu, at the pointer (window coordinates): the store opens it as a surface (OpenMenu). */
  menu: (s: State, target: Menu['target'], at: { x: number; y: number }) => dispatch({ type: 'OpenMenu', window: s.window, target, at }),
  /** wubble's own menu of its UI, Chrome's commands and the store's shortcuts (the host's menu.open), out of `at`. */
  ownMenu: (menu: 'sidebar' | 'reload', at: { x: number; y: number }) => request('menu.open', { menu, ...at }),
  pickMenu: (s: State, index: number) => dispatch({ type: 'MenuPick', window: s.window, index }),
  /** The submenus of the window's menu that show (tabmenu.rs Menu::open): each a submenu's row of the one before. */
  subMenu: (s: State, open: number[]) => dispatch({ type: 'MenuSub', window: s.window, open }),
  rename: (folder: number, name: string) => dispatch({ type: 'RenameFolder', folder, name }),
  /** A press on a row's sound badge: the tab's mute; a row without a tab is marked only by its site's. */
  mute: (tab: Tab) => dispatch(tab.live ? { type: 'ToggleMute', row: tab.id } : { type: 'ToggleMuteSite', row: tab.id }),
  /** The agent mark on a row, and the command: every agent app's connection ends (StopAgents). */
  stopAgents: () => dispatch({ type: 'StopAgents' }),
  /** The window's Space tidied by site (the host reads each address's site: tabs.tidy), its duplicates closed. */
  tidy: () => request('tabs.tidy'),
  dedupe: (s: State) => dispatch({ type: 'CloseDuplicates', window: s.window }),
  /** The rows back as they were before the last tidy (UndoTidyTabs; the tidy's toast has the same as its button). */
  undoTidy: (s: State) => dispatch({ type: 'UndoTidyTabs', window: s.window }),
  /* Boosts (boosting.rs): the editor on the shown page, a Boost on or off, the editor's changes */
  newBoost: (s: State) => dispatch({ type: 'NewBoost', window: s.window }),
  editBoost: (s: State, id: number) => dispatch({ type: 'EditBoost', window: s.window, id }),
  toggleBoost: (s: State, id: number) => dispatch({ type: 'ToggleBoost', window: s.window, id }),
  /** an Edit as serde writes it: `{ Css: '…' }`, `{ Tint: null }`, `'Done'` */
  boostEdit: (s: State, edit: object | string) => dispatch({ type: 'BoostEdit', window: s.window, edit }),
  /** A page tool on this window's selected page (pagetools.rs Tool, as serde writes it). */
  tool: (s: State, tool: string | object) => dispatch({ type: 'PageTool', window: s.window, tool }),
  /** A recently closed tab brought back where it was (the command bar's rows). */
  reopen: (s: State, row: number) => dispatch({ type: 'ReopenClosed', window: s.window, row }),
  back: () => request('tab.back'),
  forward: () => request('tab.forward'),
  reload: () => request('tab.reload'),
  stop: () => request('tab.stop'),
  /** The bookmark sheet for the page (IDC_BOOKMARK_THIS_TAB, as Ctrl+D): the star in the address pill and the command bar's row */
  bookmark: () => request('cmd.bookmark'),
  /** The back (or forward) button's right click: the page's history there, as the store's menu (OpenHistory). */
  history: async (s: State, row: number, forward: boolean, at: { x: number; y: number }) => {
    const entries = await request<{ title: string; offset: number }[]>('tab.history', { forward });
    return dispatch({ type: 'OpenHistory', window: s.window, row, at, entries: entries.map(e => [e.title, e.offset]) });
  },
};
