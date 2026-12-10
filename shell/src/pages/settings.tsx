// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/pages/settings.tsx. Part of wubble, GPL-3.0-only.
//
// Changed: a page of its own in a tab (chrome://wubble-settings; //wubble/pages.h). The settings are the store's
// (wubble-core state.rs: the sidebar's mode, the sleep policy, Appearance), read from the page's handler
// (`page.state`, then `state` events, with the store's defaults for Reset and the Space of the window it shows in for
// the accent) and changed through its one op (`settings.dispatch`: the store's SetSidebarMode, SetSleep, SetAppearance),
// so every window follows at once and they are saved with the store. What Chrome owns (search engine, startup, the
// default browser, privacy, permissions, clearing data, extensions, downloads) is a link to Chrome's own settings page
// where the design has its stand-ins. Rows: the design's where the store has the setting (Sidebar, Calmer motion);
// wubble's for the rest (Liquid at rest: breathe; the sleep policy's two delays, segments as the design's "Archive tabs
// left unopened for"); the shortcuts wubble has. Left out with what they need: the Spaces' accents (the store's Space
// themes have dyes too), the liquid's strength, glass, sheen and zoom, the picker, swatches, hold and confirm buttons
// (nothing here picks from a menu, destroys or confirms) and the Source panel's button. Import is wubble's (the design
// has none), built from the same rows, cards and Toggles: the sources the host finds or the user picks with Chrome's
// file chooser, the data each has, when each was imported before, and the last import's report (//wubble/import.h; ops
// import.detect, import.choose, import.run); the host looks for sources when the section first comes into view, and
// reads and writes everything; the page only asks. Extensions is wubble 0.6.6's section (tag v0.6.6,
// crates/wubble-ui/ui/components/extensions-section.slint, the owner's own) on Chrome's own extension system
// (//wubble/extensions.h InstalledExtensions; ops extensions.*): the installed list with each one's version, what it
// may do (Chrome's warnings), Options, its switch, Remove (Chrome's confirmation) and "Allow in private windows", and
// the two ways to install (a .crx file, which Chrome's install dialog confirms, or an unpacked folder); each change
// applies at once, as on chrome://extensions, which stays a link with the Web Store. "Picture in picture on tab
// switch" is Chrome's own setting's default (pip.auto).
/**
 * wubble://settings — the browser's settings, built from the Touch everything controls.
 *
 * - Every row is data (ROWS): the search, the section folds, the nav's dimming and each section's
 *   Reset all read the same table, so a new setting is one line there plus its control.
 * - The nav and the search are pinned by transform, from the scroll view's own position (ScrollCtx),
 *   so they rubber-band with the page at its ends instead of sticking rigidly.
 */
import { signal } from '@preact/signals';
import type { ComponentChildren } from 'preact';
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'preact/hooks';
import { request, watch } from '../bridge';
import { K, Stretch, appearance, clamp, reducedMotion, spring, squashOf } from '../core/physics';
import { motion, size, space, spaces } from '../core/tokens';
import { Icon, Mark, PAGE_ICON } from '../browser/icons';
import { SpaceEdit, type Editable, type SpaceOps } from '../browser/space-edit';
import { SpaceGlyph } from '../browser/tabs';
import { PAGE_LINKS, PAGE_TITLES, PAGE_URLS, type Appearance, type PageToolPrefs } from '../browser/model';
import { ScrollCtx } from '../browser/scroller';
import { RM, Segmented, Swap, Toggle, pageVars, spr, stretchOf, useLoop } from './touch-kit';
import './settings.css';

/* ───────────────────────────── the settings, as data ───────────────────────────── */

// @source settings-data
/** The store's settings (//wubble/pages.cc SettingsState), as serde writes them. */
interface Saved {
  sidebar: { mode: 'Extended' | 'Rail' | 'Hidden'; width: number };
  sleep: { freeze_after: number | null; discard_after: number | null };
  appearance: Appearance;
  agents: { host: boolean };
  /** auto-archive (wubble-core archive.rs ArchiveAfter's stored words) */
  archive: { after: ArchiveAfter };
  /** Boosts apply (boosting.rs); SponsorBlock (sponsor.rs Config: only `enabled` is the page's) */
  boosting: boolean; sponsor: { enabled: boolean };
  pagetools: PageToolPrefs;
  /** media/downloader.rs MediaPrefs */
  media: { enabled: boolean; youtube: boolean; quality: string; save_dir: string; ask_each_time: boolean; concurrency: number; min_bytes: number };
  /** update.rs UpdatePrefs: checks off by default */
  update: { check: boolean; last_check: number };
  browse: BrowsePrefs;
  /** the quit key quits only when pressed twice or held (wubble-core quit.rs) */
  warn_quit: boolean;
}
/** prefs.rs BrowsePrefs: peek, full URLs, tabs kept awake, history kept, video controls, pages' motion and contrast. */
interface BrowsePrefs {
  peek: boolean; full_urls: boolean; keep_pinned_loaded: boolean; never_sleep: string[]; history_days: number | null;
  video_controls: boolean; motion: 'auto' | 'reduce' | 'allow'; contrast: 'auto' | 'more' | 'forced';
}
type ArchiveAfter = 'off' | '12h' | '24h' | '7d' | '30d';
interface SettingsState extends Partial<Saved> {
  defaults?: Saved; version?: string; space?: { name: string; theme: { accent: string } }; import?: ImportStatus; mcp?: McpInfo;
  extensions?: Installed; autoPip?: boolean;
  /** the sites whose video controls were hidden from their strip (video.rs VideoPrefs.hidden) */
  video?: { hidden: string[] };
  /** what SponsorBlock's data licence asks to be shown beside its setting (sponsor.rs ATTRIBUTION) */
  sponsorAttribution?: string;
  /** media.quality's choices (media/select.rs QUALITY_WORDS) */
  qualities?: string[];
  /** every Space (//wubble/pages.cc SettingsState): Settings > Spaces edits it, a route opens in it, it keeps its tabs in
   *  its container */
  spaces?: (Editable & { container: string })[];
  /** the store's routes (routing.rs Route), and the containers a Space may keep its tabs in (none while Helium's
   *  containers flag is off) */
  routes?: Route[]; containers?: { id: string; name: string }[];
  /** Wubble's version and the updater in this run (update.rs current, Status) */
  wubbleVersion?: string; updateStatus?: UpdateStatus;
}
/** A site's links open in a Space: the address contains `pattern`, or is it (scheme, www. and a last / aside). */
interface Route { pattern: string; matching: Matching; space: number }
type Matching = 'Contains' | 'EqualTo';
const MATCHING: { id: Matching; label: string }[] = [{ id: 'Contains', label: 'Contains' }, { id: 'EqualTo', label: 'Is' }];
/** update.rs Status, as serde writes it */
type UpdateStatus = { state: 'Idle' | 'Checking' | 'UpToDate' | 'Ready' } | { state: 'Available'; version: string }
  | { state: 'Failed'; why: 'Unreachable' | 'Unreadable' | 'NoBuild' };
/** What Settings > Updates says of each status (wubble 0.6.6's update.rs `view`), and of each failure. */
const UPDATE_TEXT: { [S in UpdateStatus['state']]: (s: Extract<UpdateStatus, { state: S }>) => string } = {
  Idle: () => 'Not checked since Wubble opened',
  Checking: () => 'Checking for updates…',
  UpToDate: () => 'Wubble is up to date',
  Available: s => `Wubble ${s.version} is out`,
  Failed: s => `Update check failed: ${UPDATE_FAILURES[s.why]}`,
  Ready: () => 'A new Wubble is installed: restart to update',
};
const UPDATE_FAILURES = { Unreachable: 'GitHub did not answer', Unreadable: 'the answer is not an update manifest', NoBuild: 'no build for this computer' };
/** The updater's buttons (pages.cc kSettingsActions): the one each status offers. */
const UPDATE_BUTTON: Partial<Record<UpdateStatus['state'], { label: string; type: string }>> = {
  Available: { label: 'Get it', type: 'GetUpdate' },
  Ready: { label: 'Restart to update', type: 'RestartToUpdate' },
};
const CHECK_NOW = { label: 'Check now', type: 'CheckUpdates' };
/** The installed extensions (//wubble/extensions.cc InstalledExtensions::Status): `permissions` are Chrome's warnings,
 *  `locked` a policy keeps it as it is; `notice` how the last install from here went. */
interface Installed {
  list: { id: string; name: string; version: string; permissions: string[]; options: boolean; enabled: boolean; private: boolean; canPrivate: boolean; locked: boolean }[];
  notice: string;
}
/** Agents (MCP) beside the store's switch (//wubble/agents.h Info): its status, the relay's command, and the agent apps
 *  found here (`apps` and `command` once the host has looked): whether wubble writes the app's file, whether the entry in
 *  it is wubble's (`added`) or one it did not write (`foreign`), whether the owner took wubble out (`out`), and why a file
 *  was left as it is. */
interface McpApp { id: string; name: string; file: string; writable: boolean; added: boolean; foreign: boolean; out: boolean; error: string }
interface McpInfo { status: string; command?: string[]; apps?: McpApp[] }
/** What an app's row says (wubble 0.6.6's agents-section: harness.rs render_agents). */
const appNote = (a: McpApp, on: boolean): string =>
  a.error ? `${a.file}: ${a.error}`
  : !a.writable ? `${a.file}: Wubble does not write this app’s file (its format is not verified); copy the entry into it.`
  : a.added ? `Added: ${a.file}`
  : a.foreign ? `${a.file}: has its own wubble entry (not managed by Wubble, left as it is)`
  : a.out ? `Left out: turning hosting on does not add Wubble here (${a.file})`
  : on ? `Not added: ${a.file}` : `Will be added: ${a.file}`;
/** The command as a shell takes it, and the server entry any app's MCP settings take (wubble 0.6.6 harness.rs
 *  shell_line, generic_entry). */
const shellLine = (command: string[]) => command.map(a => /^[\w/.+=:@-]+$/.test(a) ? a : `'${a.replace(/'/g, `'\\''`)}'`).join(' ');
const entryOf = ([command, ...args]: string[]) => JSON.stringify({ wubble: { command, args } }, null, 2);
/** Puts `text` on the clipboard (a WebUI page may write it on a click). */
const copy = (text: string) => navigator.clipboard.writeText(text).catch(() => {});

/** The profile import, as the host keeps it (//wubble/import.cc ProfileImport::Status). */
type ItemId = 'spaces' | 'bookmarks' | 'history' | 'passwords';
/** A source; `imported`: when the store last recorded an import from it (ms). */
interface ImportSource { id: string; name: string; profile: string; path: string; picked: boolean; imported?: number; items: { id: ItemId; why?: string }[] }
/** What an import did with one kind of data: Arc's spaces as the store reports them (Effect::Imported), the passwords
 *  as the profile's store holds them after (added, never-save sites, saved here already with another password or the
 *  same, unreadable), or an error. */
interface ReportRow {
  item: ItemId; error?: string; note?: string; skipped?: number;
  spaces?: number; known?: number; essentials?: number; overflow?: number;
  count?: number; blocked?: number; kept?: number; already?: number;
}
interface ImportStatus {
  detection: 'none' | 'detecting' | 'ready'; sources: ImportSource[]; notice: string;
  job: { phase: 'idle' | 'running' | 'done'; source?: { name: string; profile: string }; step?: 'chrome' | 'passwords' | 'store'; report: ReportRow[] };
}
/** Each kind of data, as the import's rows name it, how its report reads, and whether importing it again adds it twice. */
const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;
/** The parts of a report that are not zero, in order. */
const parts = (...xs: (string | false | 0 | undefined)[]) => xs.filter(Boolean).join('; ');
const ITEMS: Record<ItemId, { title: string; twice?: boolean; report(r: ReportRow): string }> = {
  spaces: { title: 'Spaces, pinned tabs and folders', report: r => parts(
    `${plural(r.spaces ?? 0, 'space')} added to the sidebar`,
    r.known && `${plural(r.known, 'space')} imported before left as ${r.known === 1 ? 'it is' : 'they are'}`,
    `${plural(r.essentials ?? 0, 'favorite')} added as essentials`,
    r.overflow && `${r.overflow} more in a Favorites folder`,
    r.skipped && `${plural(r.skipped, 'item')} Wubble cannot open left out`) },
  bookmarks: { title: 'Bookmarks', twice: true, report: () => 'added to Bookmarks' },
  history: { title: 'History', twice: true, report: () => 'added to History' },
  passwords: { title: 'Passwords', report: r => parts(
    `${plural(r.count ?? 0, 'password')} added to Passwords`,
    r.blocked && `${plural(r.blocked, 'never-save site')} added`,
    r.kept && `${plural(r.kept, 'login')} saved here with another password: kept yours`,
    r.already && `${r.already} saved here already`,
    r.skipped && `${r.skipped} could not be read`) },
};
const STEPS = { chrome: 'bookmarks and history', passwords: 'passwords', store: 'spaces' };
const sourceName = (s: { name: string; profile: string }) => s.profile && s.profile !== s.name ? `${s.name} · ${s.profile}` : s.name;
const itemKey = (source: string, item: ItemId) => `${source}\n${item}`;
/** A source imported from before: when, and what would come in a second time (Chrome's importer adds bookmarks and
 *  history again; spaces and passwords already here are left as they are). */
function importedBefore(source: ImportSource) {
  if (!source.imported) return '';
  const when = new Date(source.imported).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
  const twice = source.items.filter(i => !i.why && ITEMS[i.id].twice).map(i => ITEMS[i.id].title.toLowerCase());
  return `Imported from here on ${when}.${twice.length ? ` Importing its ${twice.join(' and ')} again adds them a second time.` : ''}`;
}

/** Each part of the store's settings, and the action that writes it (one of the page's: pages.cc kSettingsActions). */
const WRITE = {
  sidebar: (s: Saved) => ({ type: 'SetSidebarMode', mode: s.sidebar.mode }),
  sleep: (s: Saved) => ({ type: 'SetSleep', sleep: s.sleep }),
  appearance: (s: Saved) => ({ type: 'SetAppearance', appearance: s.appearance }),
  agents: (s: Saved) => ({ type: 'SetAgents', agents: s.agents }),
  archive: (s: Saved) => ({ type: 'SetArchive', after: s.archive.after }),
  boosting: (s: Saved) => ({ type: 'SetBoosting', on: s.boosting }),
  sponsor: (s: Saved) => ({ type: 'SetSponsor', on: s.sponsor.enabled }),
  pagetools: (s: Saved) => ({ type: 'SetPageTools', pagetools: s.pagetools }),
  media: (s: Saved) => ({ type: 'SetMedia', media: s.media }),
  browse: (s: Saved) => ({ type: 'SetBrowse', browse: s.browse }),
  update: (s: Saved) => ({ type: 'SetUpdates', on: s.update.check }),
  warnQuit: (s: Saved) => ({ type: 'SetWarnQuit', on: s.warn_quit }),
};
type Part = keyof typeof WRITE;
/** Each setting: the part it is in, how to read it and how to change it. */
const SETTINGS = {
  sidebar: { part: 'sidebar', get: (s: Saved) => s.sidebar.mode, put: (s: Saved, v: Saved['sidebar']['mode']) => ({ ...s, sidebar: { ...s.sidebar, mode: v } }) },
  freeze: { part: 'sleep', get: (s: Saved) => s.sleep.freeze_after, put: (s: Saved, v: number | null) => ({ ...s, sleep: { ...s.sleep, freeze_after: v } }) },
  discard: { part: 'sleep', get: (s: Saved) => s.sleep.discard_after, put: (s: Saved, v: number | null) => ({ ...s, sleep: { ...s.sleep, discard_after: v } }) },
  breathe: { part: 'appearance', get: (s: Saved) => s.appearance.breathe, put: (s: Saved, v: boolean) => ({ ...s, appearance: { ...s.appearance, breathe: v } }) },
  calm: { part: 'appearance', get: (s: Saved) => s.appearance.calm, put: (s: Saved, v: boolean) => ({ ...s, appearance: { ...s.appearance, calm: v } }) },
  archive: { part: 'archive', get: (s: Saved) => s.archive.after, put: (s: Saved, v: ArchiveAfter) => ({ ...s, archive: { ...s.archive, after: v } }) },
  touch: { part: 'appearance', get: (s: Saved) => s.appearance.touch, put: (s: Saved, v: Saved['appearance']['touch']) => ({ ...s, appearance: { ...s.appearance, touch: v } }) },
  // the Space's colours on pages (wubble-core theme.rs) and the light or dark pages are told
  scheme: { part: 'appearance', get: (s: Saved) => s.appearance.scheme, put: (s: Saved, v: Saved['appearance']['scheme']) => ({ ...s, appearance: { ...s.appearance, scheme: v } }) },
  selectionTint: { part: 'appearance', get: (s: Saved) => s.appearance.selection_tint, put: (s: Saved, v: boolean) => ({ ...s, appearance: { ...s.appearance, selection_tint: v } }) },
  pageColour: { part: 'appearance', get: (s: Saved) => s.appearance.page_colour, put: (s: Saved, v: boolean) => ({ ...s, appearance: { ...s.appearance, page_colour: v } }) },
  mcp: { part: 'agents', get: (s: Saved) => s.agents.host, put: (s: Saved, v: boolean) => ({ ...s, agents: { ...s.agents, host: v } }) },
  boosting: { part: 'boosting', get: (s: Saved) => s.boosting, put: (s: Saved, v: boolean) => ({ ...s, boosting: v }) },
  sponsor: { part: 'sponsor', get: (s: Saved) => s.sponsor.enabled, put: (s: Saved, v: boolean) => ({ ...s, sponsor: { ...s.sponsor, enabled: v } }) },
  pageTheme: { part: 'pagetools', get: (s: Saved) => s.pagetools.theme, put: (s: Saved, v: PageToolPrefs['theme']) => ({ ...s, pagetools: { ...s.pagetools, theme: v } }) },
  shotOutput: { part: 'pagetools', get: (s: Saved) => s.pagetools.shot, put: (s: Saved, v: PageToolPrefs['shot']) => ({ ...s, pagetools: { ...s.pagetools, shot: v } }) },
  mediaOn: { part: 'media', get: (s: Saved) => s.media.enabled, put: (s: Saved, v: boolean) => ({ ...s, media: { ...s.media, enabled: v } }) },
  youtube: { part: 'media', get: (s: Saved) => s.media.youtube, put: (s: Saved, v: boolean) => ({ ...s, media: { ...s.media, youtube: v } }) },
  warnQuit: { part: 'warnQuit', get: (s: Saved) => s.warn_quit, put: (s: Saved, v: boolean) => ({ ...s, warn_quit: v }) },
  quality: { part: 'media', get: (s: Saved) => s.media.quality, put: (s: Saved, v: string) => ({ ...s, media: { ...s.media, quality: v } }) },
  askQuality: { part: 'media', get: (s: Saved) => s.media.ask_each_time, put: (s: Saved, v: boolean) => ({ ...s, media: { ...s.media, ask_each_time: v } }) },
  saveDir: { part: 'media', get: (s: Saved) => s.media.save_dir, put: (s: Saved, v: string) => ({ ...s, media: { ...s.media, save_dir: v } }) },
  minBytes: { part: 'media', get: (s: Saved) => s.media.min_bytes, put: (s: Saved, v: number) => ({ ...s, media: { ...s.media, min_bytes: v } }) },
  // prefs.rs BrowsePrefs, one setting each
  peek: { part: 'browse', get: (s: Saved) => s.browse.peek, put: (s: Saved, v: boolean) => ({ ...s, browse: { ...s.browse, peek: v } }) },
  fullUrls: { part: 'browse', get: (s: Saved) => s.browse.full_urls, put: (s: Saved, v: boolean) => ({ ...s, browse: { ...s.browse, full_urls: v } }) },
  keepPinned: { part: 'browse', get: (s: Saved) => s.browse.keep_pinned_loaded, put: (s: Saved, v: boolean) => ({ ...s, browse: { ...s.browse, keep_pinned_loaded: v } }) },
  neverSleep: { part: 'browse', get: (s: Saved) => s.browse.never_sleep, put: (s: Saved, v: string[]) => ({ ...s, browse: { ...s.browse, never_sleep: v } }) },
  historyDays: { part: 'browse', get: (s: Saved) => s.browse.history_days, put: (s: Saved, v: number | null) => ({ ...s, browse: { ...s.browse, history_days: v } }) },
  videoControls: { part: 'browse', get: (s: Saved) => s.browse.video_controls, put: (s: Saved, v: boolean) => ({ ...s, browse: { ...s.browse, video_controls: v } }) },
  motion: { part: 'browse', get: (s: Saved) => s.browse.motion, put: (s: Saved, v: BrowsePrefs['motion']) => ({ ...s, browse: { ...s.browse, motion: v } }) },
  contrast: { part: 'browse', get: (s: Saved) => s.browse.contrast, put: (s: Saved, v: BrowsePrefs['contrast']) => ({ ...s, browse: { ...s.browse, contrast: v } }) },
  // pagetools: the link hints' letters and the reader's offer on articles
  hints: { part: 'pagetools', get: (s: Saved) => s.pagetools.hints, put: (s: Saved, v: string) => ({ ...s, pagetools: { ...s.pagetools, hints: v } }) },
  readerDetect: { part: 'pagetools', get: (s: Saved) => s.pagetools.reader.detect, put: (s: Saved, v: boolean) => ({ ...s, pagetools: { ...s.pagetools, reader: { ...s.pagetools.reader, detect: v } } }) },
  updates: { part: 'update', get: (s: Saved) => s.update.check, put: (s: Saved, v: boolean) => ({ ...s, update: { ...s.update, check: v } }) },
} as const satisfies Record<string, { part: Part; get(s: Saved): unknown; put(s: Saved, v: never): Saved }>;
type Key = keyof typeof SETTINGS;
/** Settings' choices for what is a word in the store (prefs.rs, hints.rs ALPHABET_WORDS), and history kept for days. */
const HINTS = [{ id: 'home-row', label: 'Home row' }, { id: 'vimium', label: 'Vimium’s' }];
const MOTION = [{ id: 'auto', label: 'Auto' }, { id: 'reduce', label: 'Reduce' }, { id: 'allow', label: 'Allow' }];
const CONTRAST = [{ id: 'auto', label: 'Auto' }, { id: 'more', label: 'More' }, { id: 'forced', label: 'Forced colours' }];
const HISTORY = [{ id: 'never', label: 'Always' }, { id: '90', label: '90 days' }, { id: '30', label: '30 days' }, { id: '7', label: 'A week' }];
/** The sizes offered for media.min_bytes (0.6.6: 64 KB by default). */
const MIN_BYTES = [{ id: '0', label: 'Off' }, { id: '65536', label: '64 KB' }, { id: '1048576', label: '1 MB' }, { id: '10485760', label: '10 MB' }];

type SecId = 'general' | 'import' | 'appearance' | 'spaces' | 'tabs' | 'extensions' | 'privacy' | 'agents' | 'downloads' | 'shortcuts' | 'updates' | 'about';
const SECTIONS: { id: SecId; title: string; icon: string }[] = [
  { id: 'general', title: 'General', icon: 'globe' },
  { id: 'import', title: 'Import', icon: 'import' },
  { id: 'appearance', title: 'Appearance', icon: 'palette' },
  { id: 'spaces', title: 'Spaces', icon: 'space' },
  { id: 'tabs', title: 'Tabs and split view', icon: 'split' },
  { id: 'extensions', title: 'Extensions', icon: 'puzzle' },
  { id: 'privacy', title: 'Privacy', icon: 'shield' },
  { id: 'agents', title: 'Agents (MCP)', icon: 'agent' },
  { id: 'downloads', title: 'Downloads', icon: 'download' },
  { id: 'shortcuts', title: 'Shortcuts', icon: 'keyboard' },
  { id: 'updates', title: 'Updates', icon: 'reload' },
  { id: 'about', title: 'About Wubble', icon: 'bubble' },
];

interface RowDef {
  id: string; sec: SecId; title: string; note?: string;
  /** extra words the search should find this row by */
  find?: string;
  /** the setting it changes, for Reset */
  key?: Key;
  /** toggle rows flip when clicked anywhere */
  kind?: 'toggle';
  /** Chrome's own settings page the row opens */
  href?: string;
  /** rows in a group share a card under a small heading */
  group?: string;
}
const ROWS: RowDef[] = [
  // the Spaces' own rows are SpacesCard's; this one is the section's line and what the search finds it by
  { id: 'spaces-list', sec: 'spaces', title: 'Your Spaces', note: 'Pick a Space to rename it, change its icon and colour (the colour tints the window’s glass and the backdrop) or delete it with its tabs. New Spaces are made from the Spaces button in the sidebar.', find: 'space workspace rename icon colour color tint delete remove agent' },
  { id: 'startup', sec: 'general', title: 'When Wubble opens', note: 'Wubble continues where you left off, unless you choose otherwise.', href: 'chrome://settings/onStartup', find: 'startup launch restore session' },
  { id: 'engine', sec: 'general', title: 'Search engine', note: 'Used by the command bar and the start page.', href: 'chrome://settings/search', find: 'google duckduckgo kagi bing ecosia suggestions' },
  { id: 'default', sec: 'general', title: 'Default browser', href: 'chrome://settings/defaultBrowser', find: 'make default' },
  { id: 'autoscroll', sec: 'general', title: 'Scroll by middle-click and drag', note: 'Middle-click a page and move the pointer: it scrolls on its own until you click or press a key. Links and text fields keep their middle-click. Chromium’s flag page turns it off, and asks for a restart.', href: 'chrome://flags/#middle-click-autoscroll', find: 'middle click autoscroll scroll wheel button pan' },
  { id: 'warnQuit', sec: 'general', key: 'warnQuit', kind: 'toggle', title: 'Warn before quitting', note: 'Ctrl+Q quits only when pressed twice or held; the first press says so.', find: 'quit exit close ctrl q confirm' },
  { id: 'chrome', sec: 'general', title: 'Everything else', note: 'Chromium’s own settings.', href: 'chrome://settings', find: 'chrome chromium advanced' },
  // wubble 0.6.6's "Open sites in a Space or container" (settings.rs ROUTING_RULES) on the store's routes (Arc's Air
  // Traffic Control, routing.rs): a row per rule, then a new one; the container is the Space's (Brave's containers,
  // Helium's flag).
  { id: 'routes', sec: 'general', group: 'Sites and Spaces', title: 'Open sites in a Space', note: 'A link from another app, or a tab a page or an extension opens on its own, opens in the Space of the first rule its address matches. Links you open from a page stay beside it.', find: 'routing route rules air traffic control site space link open' },
  { id: 'containers', sec: 'general', group: 'Sites and Spaces', title: 'Containers', find: 'container partition cookies site data separate identity accounts' },

  { id: 'import-found', sec: 'import', title: 'From this computer', note: 'Browsers Wubble found here. It looks when this section first comes into view, reading only which profiles each has; nothing is imported until you choose, and nothing leaves this computer.', find: 'import migrate arc chrome chromium brave vivaldi edge opera helium firefox zen bookmarks history passwords spaces' },
  { id: 'import-pick', sec: 'import', title: 'From a file or folder', note: 'Arc’s StorableSidebar.json or its whole folder copied from a Mac or PC, a browser’s profile folder, or a bookmarks .html file.', find: 'import migrate arc storablesidebar json folder profile mac windows html bookmarks file' },

  { id: 'sidebar', sec: 'appearance', key: 'sidebar', title: 'Sidebar', find: 'rail icons hidden full' },
  { id: 'breathe', sec: 'appearance', key: 'breathe', kind: 'toggle', title: 'Liquid at rest', note: 'The liquid behind the window and the start page’s bubble keep drifting when nothing moves. Off, they settle and cost nothing.', find: 'background backdrop liquid wallpaper breathe animation battery' },
  { id: 'touch', sec: 'appearance', key: 'touch', title: 'Touch-sized rows', note: `Tab rows grow to ${size.rowTall} px while you use a finger, or always, or never.`, find: 'touch screen finger tablet rows size' },
  { id: 'boosting', sec: 'appearance', key: 'boosting', kind: 'toggle', title: 'Boosts', note: 'Your own CSS and scripts for sites. Make one from the site button beside the address. Off, no page gets any.', find: 'boost css script style userstyle userscript custom site zap' },
  // wubble 0.6.6's page theme default (pagetheme.rs; a site's own, from the command bar, wins)
  { id: 'pageTheme', sec: 'appearance', key: 'pageTheme', title: 'Websites', note: 'Auto follows each site’s own choice. “Dark mode for this site” in the command bar sets one site.', find: 'dark mode light theme page site night colours colors' },
  { id: 'calm', sec: 'appearance', key: 'calm', kind: 'toggle', title: 'Calmer motion', note: 'Controls settle at once, without stretch or overshoot, and Chromium’s menus and bubbles open without animation. It follows your system’s reduce-motion setting; on, it applies whatever that says.', find: 'reduce motion animation accessibility system os' },
  { id: 'fullUrls', sec: 'appearance', key: 'fullUrls', kind: 'toggle', title: 'Always show full URLs', note: 'The address field shows the scheme, the whole host and the path, not only the site.', find: 'address bar url https www path' },

  // 0.6.6's page rows: what Wubble does on the pages themselves
  { id: 'scheme', sec: 'appearance', group: 'On pages', key: 'scheme', title: 'Light or dark', note: 'What pages are told to use when they have both. System follows your desktop. The window stays dark.', find: 'light dark mode theme scheme prefers-color-scheme system night' },
  { id: 'selectionTint', sec: 'appearance', group: 'On pages', key: 'selectionTint', kind: 'toggle', title: 'Selection in the Space’s colour', note: 'Text you select on a page is highlighted in the Space’s colour, unless the page styles it itself.', find: 'selection highlight select text colour color accent space tint' },
  { id: 'pageColour', sec: 'appearance', group: 'On pages', key: 'pageColour', kind: 'toggle', title: 'Page colour around the page', note: 'A band in the page’s own colour (its theme colour, else its top edge) frames it. Off, the Space’s liquid does.', find: 'page colour color theme-color frame band border tint site' },
  { id: 'motion', sec: 'appearance', group: 'On pages', key: 'motion', title: 'Reduce motion on pages', note: 'What pages are told about animation: Auto follows your system, Reduce asks for less, Allow asks for none to be cut.', find: 'prefers-reduced-motion animation accessibility' },
  { id: 'contrast', sec: 'appearance', group: 'On pages', key: 'contrast', title: 'Contrast on pages', note: 'More asks pages for stronger contrast; Forced colours also has Chromium draw them in the system’s colours.', find: 'prefers-contrast forced colors high contrast accessibility' },
  { id: 'minfont', sec: 'appearance', group: 'On pages', title: 'Minimum font size', note: 'Chromium’s fonts page, and the size no text goes below.', href: 'chrome://settings/fonts', find: 'font text size smallest zoom' },
  { id: 'readerDetect', sec: 'appearance', group: 'On pages', key: 'readerDetect', kind: 'toggle', title: 'Offer reader mode on articles', note: 'A book appears beside the address when a page reads as an article. Off, the reader opens only from the command bar or its key.', find: 'reader mode article book detect' },
  { id: 'hints', sec: 'appearance', group: 'On pages', key: 'hints', title: 'Link hint letters', note: 'The letters the link hints are made of (Alt F).', find: 'link hints keyboard vimium letters home row' },
  { id: 'videoControls', sec: 'appearance', group: 'On pages', key: 'videoControls', kind: 'toggle', title: 'Video controls on pages', note: 'The strip over a page’s video: speed, picture in picture, saving. Off, none shows on any page.', find: 'video strip controls speed pip overlay' },
  { id: 'videoHidden', sec: 'appearance', group: 'On pages', title: 'Sites where video controls are hidden', note: 'Hidden from the strip’s own menu; choose a site to show them there again.', find: 'video controls hidden sites show unhide' },

  { id: 'peek', sec: 'tabs', key: 'peek', kind: 'toggle', title: 'Open links in a peek', note: 'Shift+click on a link shows its page in a card over this one. Off, Chromium opens its own window.', find: 'glance preview shift click link card' },
  { id: 'freeze', sec: 'tabs', key: 'freeze', title: 'Freeze tabs you leave after', note: 'A frozen page keeps its place and scroll but stops running.', find: 'sleep memory performance battery' },
  { id: 'autopip', sec: 'tabs', kind: 'toggle', title: 'Picture in picture on tab switch', note: 'A playing video follows you into a small window when you switch away from its tab, and comes back when you return. A site’s own choice in Chromium’s settings still wins.', find: 'pip picture in picture video mini player auto' },
  // the design's settings row (`archive`, its segments 12h, 1d, 1w, never) with 0.6.6's choices (archive.after)
  { id: 'archive', sec: 'tabs', key: 'archive', title: 'Archive tabs left unopened for', note: 'An unpinned tab you have not opened for this long closes into the archive, where you can open it again. Pinned tabs, the tabs on screen and tabs playing sound stay.', find: 'archive auto close idle old unused tabs clean' },
  { id: 'discard', sec: 'tabs', key: 'discard', title: 'Unload tabs you leave after', note: 'An unloaded page loads again when you come back to it. Pages playing sound or sharing your screen stay awake.', find: 'sleep memory performance discard' },

  { id: 'keepPinned', sec: 'tabs', key: 'keepPinned', kind: 'toggle', title: 'Keep pinned tabs loaded', note: 'Pinned tabs and essentials are never frozen or unloaded, however long you leave them.', find: 'sleep pinned essentials freeze unload memory' },
  { id: 'neverSleep', sec: 'tabs', key: 'neverSleep', title: 'Never put these sites to sleep', note: 'A site here, and every page below it, stays awake.', find: 'sleep sites freeze unload memory exceptions allowlist' },

  { id: 'ext-install', sec: 'extensions', title: 'Install an extension', note: 'A .crx file asks first; an unpacked folder loads as it is and turns on developer mode.', find: 'install add crx unpacked folder developer load ublock adblock add-ons plugins' },
  { id: 'ext-store', sec: 'extensions', title: 'Chrome Web Store', href: 'https://chromewebstore.google.com', find: 'web store add-ons find get' },
  { id: 'ext-chrome', sec: 'extensions', title: 'All extension settings', note: 'Chromium’s extensions page: site access, shortcuts, errors and developer mode.', href: 'chrome://extensions', find: 'chrome developer mode site access shortcuts errors' },

  { id: 'privacy', sec: 'privacy', title: 'Privacy and security', href: 'chrome://settings/privacy', find: 'cookies tracking https secure safe browsing' },
  { id: 'permissions', sec: 'privacy', title: 'Site permissions', note: 'Camera, microphone, location and notifications, site by site.', href: 'chrome://settings/content', find: 'permissions site camera webcam video microphone audio voice location gps notifications alerts' },
  { id: 'sponsor', sec: 'privacy', key: 'sponsor', kind: 'toggle', title: 'Skip sponsor segments on YouTube', note: 'Off, nothing is asked. On, Wubble asks SponsorBlock about each YouTube video you watch (by a short hash of its id) and skips its sponsor segments.', find: 'sponsorblock sponsor youtube skip ads segments intro outro' },
  { id: 'blocker', sec: 'privacy', title: 'Block ads and trackers', note: 'uBlock Origin’s own dashboard: filter lists, sites where it is off, cookie banners and tracking parameters.', href: 'chrome-extension://blockjmkbacgjkknlgpkjjiijinjdanf/dashboard.html', find: 'ublock origin ads trackers filter lists adblock cookie banners' },
  { id: 'zoom', sec: 'privacy', title: 'Page zoom', note: 'The zoom each site is kept at, and the default for the rest.', href: 'chrome://settings/content/zoomLevels', find: 'zoom levels site magnify scale default page zoom' },
  { id: 'historyDays', sec: 'privacy', key: 'historyDays', title: 'Keep history for', note: 'Older visits are deleted when a window opens and when you change this. Always keeps Chromium’s own expiry.', find: 'history days delete old expire keep' },
  { id: 'clear', sec: 'privacy', title: 'Clear browsing data', note: 'History, cookies and cached files.', href: 'chrome://settings/clearBrowserData', find: 'delete history cookies cache' },
  { id: 'passwords', sec: 'privacy', title: 'Passwords and passkeys', href: PAGE_URLS.passwords, find: 'password passkey autofill' },

  // Ported from wubble 0.6.6's Agents (MCP) group (crates/wubble-ui/ui/components/agents-section.slint, its rows from
  // host/harness.rs): the switch and its status, the agent apps found here, the relay command and the entry to copy,
  // and what being findable means. Left out with what they need: Add and Remove (0.6.6 wrote wubble's entry into each
  // app's file; here each app's row copies the entry) and the activity page.
  { id: 'mcp', sec: 'agents', key: 'mcp', kind: 'toggle', title: 'Host Wubble’s MCP server', note: 'Off: nothing is hosted, no agent can reach Wubble.', find: 'mcp agent ai claude automation devtools remote debugging hosting' },
  { id: 'mcp-apps', sec: 'agents', title: 'Agent apps', find: 'mcp claude code codex cursor gemini zed vs code opencode' },
  { id: 'mcp-command', sec: 'agents', title: 'Relay command', find: 'mcp npx wubble-mcp copy' },
  { id: 'mcp-entry', sec: 'agents', title: 'Server entry (any app)', find: 'mcp json config copy' },
  { id: 'mcp-access', sec: 'agents', title: 'Being findable is not access', note: 'Nothing is hosted while the switch is off. While it is on, Wubble listens only on a socket private to your user (never a network port), and every connection needs your approval on screen before an agent can touch a tab.', find: 'mcp security socket port approval' },

  { id: 'downloads', sec: 'downloads', title: 'Where files go', note: 'The folder, and whether to ask each time.', href: 'chrome://settings/downloads', find: 'folder location directory save ask' },
  { id: 'shotOutput', sec: 'downloads', key: 'shotOutput', title: 'Screenshots', note: 'Where a screenshot goes: the Downloads folder, the clipboard, or both.', find: 'screenshot capture image png clipboard copy save' },
  { id: 'history', sec: 'downloads', title: 'Your downloads', href: PAGE_URLS.downloads, find: 'files list' },
  // Ported from wubble 0.6.6's media settings (crates/wubble-core/src/settings.rs MEDIA_*, their labels): the video
  // controls' save button and its menu (media/downloader.rs).
  { id: 'mediaOn', sec: 'downloads', group: 'Saving videos', key: 'mediaOn', kind: 'toggle', title: 'Offer to save videos and audio', note: 'The video controls get a save button for the streams a page plays.', find: 'media video audio save download stream hls dash' },
  { id: 'askQuality', sec: 'downloads', group: 'Saving videos', key: 'askQuality', kind: 'toggle', title: 'Ask which quality each time', note: 'Off, the save button saves the quality below at once.', find: 'media video quality menu' },
  { id: 'quality', sec: 'downloads', group: 'Saving videos', key: 'quality', title: 'Video quality', find: 'media video resolution 1080p 720p 480p best smallest' },
  { id: 'saveDir', sec: 'downloads', group: 'Saving videos', key: 'saveDir', title: 'Save videos to', note: 'Empty: the downloads folder.', find: 'media video folder location directory' },
  { id: 'minBytes', sec: 'downloads', group: 'Saving videos', key: 'minBytes', title: 'Skip files smaller than', note: 'Sounds and pings a page plays are not offered.', find: 'media audio small size minimum' },
  { id: 'youtube', sec: 'downloads', group: 'Saving videos', key: 'youtube', kind: 'toggle', title: 'Look up YouTube video formats (asks YouTube)', note: 'A request Wubble makes itself, to YouTube’s player, for a YouTube page’s formats.', find: 'media youtube video formats lookup' },

  // Every key wubble takes: Chrome's, where wubble runs the command its own way, and 0.6.6's (crates/wubble-core/src/keys.rs
  // DEFAULTS, Linux). A table with a row each: `Ctrl+S` is the sidebar here (the design), not Chrome's Save page.
  ...([
    ['Command bar', 'Ctrl L  Ctrl K'], ['New tab', 'Ctrl T'], ['Search tabs', 'Ctrl Shift A'], ['Close tab', 'Ctrl W'],
    ['Reopen closed tab', 'Ctrl Shift T  Ctrl Z'], ['Next and previous tab', 'Ctrl Tab  Ctrl Shift Tab'], ['Go to tab', 'Ctrl 1 … 9'],
    ['Move tab up and down', 'Ctrl Shift PgUp  Ctrl Shift PgDn'], ['Pin tab', 'Ctrl Shift D'], ['Copy the page address', 'Ctrl Shift C'],
    ['Go to Space', 'Alt 1 … 9  Alt 0'], ['Next and previous Space', 'Ctrl Alt →  Ctrl Alt ←'], ['Toggle the sidebar', 'Ctrl S  Ctrl Alt Z'],
    ['Split with the next tab, unsplit', 'Ctrl \\  Ctrl Shift \\'], ['Move among address, sidebar and page', 'F6  Shift F6'],
    ['Next and previous window', 'Ctrl `  Ctrl Shift `'], ['Settings', 'Ctrl ,'], ['Tasks', 'Shift Esc'],
    ['Peek at a link', 'Shift Click'], ['Back and forward', 'Alt ←  Alt →'], ['Reload', 'Ctrl R'], ['Link hints', 'Alt F'],
    ['Reader mode', 'Ctrl Alt R'], ['Screenshot of a region', 'Ctrl Shift S'],
  ] as const)
    .map(([t, k]): RowDef => ({ id: `kbd-${t}`, sec: 'shortcuts', title: t, find: `keyboard shortcut ${k}` })),

  // wubble 0.6.6's Updates group (crates/wubble-ui/ui/components/settings.slint): the switch, then the version with its
  // status and the one button it offers
  { id: 'updates', sec: 'updates', key: 'updates', kind: 'toggle', title: 'Check for updates when Wubble opens', note: 'Asks GitHub for the newest release, at most every 6 hours; nothing else is sent. Off, Wubble asks nothing.', find: 'update upgrade new version release github automatic' },
  { id: 'update-status', sec: 'updates', title: 'Wubble', find: 'update upgrade version release check now restart get' },

  { id: 'version', sec: 'about', title: 'Wubble', find: 'version update chromium' },
  { id: 'licence', sec: 'about', title: 'Licence', note: 'Wubble is free software under the GNU General Public License, version 3 only. You may use, study, share and change it.', find: 'license gpl free software open source copyright' },
  { id: 'credits', sec: 'about', title: 'Credits', note: 'Built on Chromium and Helium (Chromium without Google’s services). Chromium’s list of the software it carries is here.', href: 'chrome://credits', find: 'helium chromium third party notices open source thanks' },
];
const KBD: Record<string, string> = Object.fromEntries(ROWS.filter(r => r.sec === 'shortcuts').map(r => [r.id, r.find!.replace('keyboard shortcut ', '')]));

/** The sleep policy's delays as segments (ms; null: never), as the design's archive segments. */
const MINUTE = 60_000;
const DELAYS: Record<'freeze' | 'discard', { id: string; label: string }[]> = {
  freeze: [{ id: String(MINUTE), label: 'A minute' }, { id: String(5 * MINUTE), label: '5 minutes' }, { id: String(15 * MINUTE), label: '15 minutes' }, { id: 'never', label: 'Never' }],
  discard: [{ id: String(15 * MINUTE), label: '15 minutes' }, { id: String(60 * MINUTE), label: 'An hour' }, { id: String(24 * 60 * MINUTE), label: 'A day' }, { id: 'never', label: 'Never' }],
};
/** 0.6.6's archive choices (archive.after), labelled as the delays above. */
const ARCHIVE: { id: ArchiveAfter; label: string }[] = [
  { id: '12h', label: '12 hours' }, { id: '24h', label: 'A day' }, { id: '7d', label: 'A week' }, { id: '30d', label: 'A month' }, { id: 'off', label: 'Never' },
];
const delayId = (ms: number | null) => ms === null ? 'never' : String(ms);
const delayOf = (id: string) => id === 'never' ? null : Number(id);

/* ───────────────────────────── the store ───────────────────────────── */

const page = signal<SettingsState>({});
watch<SettingsState>('page.state', 'state', next => {
  page.value = next;
  Object.assign(appearance, next.appearance);
  RM.on = appearance.calm || reducedMotion();
});
/** Writes the parts that `keys` are in, as `s` has them. */
const dispatch = (action: object) => request('settings.dispatch', { action }).catch(() => {});
const save = (s: Saved, keys: Key[]) => [...new Set(keys.map(k => SETTINGS[k].part))].forEach(part => dispatch(WRITE[part](s)));
const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** A section's rows, in runs that share a group (the first run usually has none). */
function groupsOf(sec: SecId) {
  const out: { name: string; rows: RowDef[] }[] = [];
  for (const r of ROWS.filter(x => x.sec === sec)) {
    const name = r.group ?? '';
    if (out.length && out[out.length - 1].name === name) out[out.length - 1].rows.push(r); else out.push({ name, rows: [r] });
  }
  return out;
}

/* ───────────────────────────── search ───────────────────────────── */

// @source settings-search
const words = (q: string) => q.toLowerCase().split(/\s+/).filter(Boolean);
/** Every word of the query appears somewhere in the row: title, note, hidden keywords or its section. */
function matches(r: RowDef, q: string) {
  const w = words(q);
  if (!w.length) return true;
  const hay = `${r.title} ${r.note ?? ''} ${r.find ?? ''} ${r.group ?? ''} ${SECTIONS.find(s => s.id === r.sec)!.title}`.toLowerCase();
  return w.every(x => hay.includes(x));
}
/** The query's words marked in the Space accent. */
function Hl({ text, q }: { text: string; q: string }) {
  const w = words(q);
  if (!w.length) return <>{text}</>;
  const re = new RegExp(`(${w.map(x => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})`, 'ig');
  return <>{text.split(re).map((part, i) => (i % 2 ? <mark key={i}>{part}</mark> : part))}</>;
}

/* ───────────────────────────── pieces ───────────────────────────── */

// @source settings-fold
/**
 * Folds a row (or a whole section) away when the search leaves it out: the height runs 1fr → 0fr while
 * the content leaves with the Overlap exit (190 ms, blur, shift), and comes back with the entrance (240 ms).
 * It clips only while it moves, so an open menu inside can still hang over the next row.
 */
function Fold({ open, children, class: cls = '' }: { open: boolean; children: ComponentChildren; class?: string }) {
  const [clip, setClip] = useState(!open);
  useEffect(() => {
    if (!open) { setClip(true); return; }
    const t = setTimeout(() => setClip(false), motion.overlap.in + 20);
    return () => clearTimeout(t);
  }, [open]);
  return <div class={`st-fold ${open ? 'open' : ''} ${clip ? 'clip' : ''} ${cls}`} aria-hidden={open ? undefined : true} inert={!open}>
    <div class="st-fold-in">{children}</div>
  </div>;
}

function Row({ def, q, on, onFlip, lead, note = def.note, children }: { def: RowDef; q: string; on?: boolean; onFlip?: () => void; lead?: ComponentChildren; note?: string; children?: ComponentChildren }) {
  const tap = !!onFlip;
  return <Fold open={matches(def, q)}>
    <div class={`st-row ${tap ? 'tap' : ''} ${on ? 'on' : ''}`}
      onClick={tap ? e => { if (!(e.target as HTMLElement).closest('button')) onFlip!(); } : undefined}>
      {lead}
      <div class="st-row-text">
        <div class="st-row-title"><Hl text={def.title} q={q} /></div>
        {note && <div class="st-row-note"><Hl text={note} q={q} /></div>}
      </div>
      {children && <div class="st-row-ctl">{children}</div>}
    </div>
  </Fold>;
}

/** A list of sites as chips (each a button that takes the site off), and with `onAdd` a field that adds one (Enter or Add). */
function SiteList({ sites, label, onAdd, onRemove }: { sites: string[]; label: string; onAdd?(site: string): void; onRemove(site: string): void }) {
  const [draft, setDraft] = useState('');
  const add = () => { const site = draft.trim(); if (site && onAdd) { onAdd(site); setDraft(''); } };
  return <div class="st-sites">
    {sites.map(site => <button key={site} class="st-chip wb-press wb-thin wb-film" aria-label={`Remove ${site}`} title="Remove" onClick={() => onRemove(site)}>
      <span>{site}</span><Icon name="close" />
    </button>)}
    {onAdd && <>
      <label class="st-search wb-thin wb-film st-site-field">
        <input type="text" value={draft} placeholder="example.com" aria-label={`${label}: add a site`} spellcheck={false}
          onInput={e => setDraft(e.currentTarget.value)} onKeyDown={e => { if (e.key === 'Enter') add(); }} />
      </label>
      <button class="tp-btn wb-press" disabled={!draft.trim()} onClick={add}><span class="tp-btn-body ghost">Add</span></button>
    </>}
  </div>;
}

/* ───────────────────────────── nav ───────────────────────────── */

// @source settings-nav
/**
 * The section list. Its indicator rides the follow spring and stretches along its travel, like the tab
 * indicator. The whole column (search + list) is pinned by transform from the scroll position, so at the
 * page's ends it rubber-bands with the page instead of sticking rigidly.
 */
const NAV = { pitch: size.control + space[1], stretchMax: 0.3 }; // 0.35 × LIST_CALM: lists are 15% calmer
function Nav({ active, open, onPick }: { active: SecId; open: Record<string, boolean>; onPick(id: SecId): void }) {
  const ind = useRef<HTMLSpanElement>(null);
  const i = SECTIONS.findIndex(s => s.id === active);
  const s = useRef({ y: spring(i * NAV.pitch), st: new Stretch(), i }).current;
  s.i = i;
  const kick = useLoop(dt => {
    const m = { v: spr(s.y, s.i * NAV.pitch, K.follow, dt) };
    const sy = Math.min(1 + NAV.stretchMax, stretchOf(s.st, s.y.x, dt, m));
    if (ind.current) {
      ind.current.style.transform = `translate3d(0,${s.y.x.toFixed(2)}px,0) scale(${squashOf(sy).toFixed(4)},${sy.toFixed(4)})`;
      ind.current.style.transformOrigin = s.st.dir > 0 ? '50% 30%' : '50% 70%';
    }
    return m.v;
  });
  useLayoutEffect(() => { if (ind.current) ind.current.style.transform = `translate3d(0,${s.y.x}px,0)`; }, []);
  useEffect(() => { kick(); }, [i]);
  return <nav class="st-nav" aria-label="Settings sections">
    <span class="st-nav-ind" ref={ind} aria-hidden="true" />
    {SECTIONS.map(sec => <button key={sec.id} class={`st-nav-btn ${sec.id === active ? 'on' : ''}`} disabled={!open[sec.id]} aria-current={sec.id === active ? 'true' : undefined}
      onClick={() => onPick(sec.id)}>
      <Icon name={sec.icon} /><span>{sec.title}</span>
    </button>)}
  </nav>;
}

/** 0.6.6's "Pages" nav group (tag v0.6.6, components/settings.slint SettingsNavList, core pages.rs PAGE_LINKS): each
 *  built-in page as a nav row that opens it in this tab, in its order; a search keeps those it matches. */
function PageNav({ q }: { q: string }) {
  const t = q.trim().toLowerCase();
  const links = PAGE_LINKS.filter(l => !t || `${PAGE_TITLES[l.id]} ${l.note} ${l.find}`.toLowerCase().includes(t));
  return links.length > 0 && <nav class="st-pages" aria-label="Pages">
    <h3 class="st-group">Pages</h3>
    {links.map(l => <a key={l.id} class="st-nav-btn" href={PAGE_URLS[l.id]} title={l.note}>
      <Icon name={PAGE_ICON[l.id]} /><span>{PAGE_TITLES[l.id]}</span>
    </a>)}
  </nav>;
}

/* ───────────────────────────── import ───────────────────────────── */

/**
 * The sources (found and picked) as rows: picking one opens its data as Toggles (what it cannot give says why) and
 * the Import button; the last import's report sits on top while it runs and after.
 */
function ImportCard({ status }: { status: ImportStatus }) {
  const [open, setOpen] = useState<string | null>(null);
  const [off, setOff] = useState<Record<string, boolean>>({});
  const { job } = status;
  const running = job.phase === 'running';
  return <div class="st-card st-import">
    {job.phase !== 'idle' && job.source && <div class="st-row st-import-job" aria-live="polite">
      <div class="st-row-text">
        <div class="st-row-title">{running ? `Importing ${STEPS[job.step ?? 'store']} from ${sourceName(job.source)}…` : `Imported from ${sourceName(job.source)}`}</div>
        {job.report.map((r, i) => <div key={i} class={`st-row-note ${r.error ? 'st-import-error' : ''}`}>
          {ITEMS[r.item].title}: {r.error ?? ITEMS[r.item].report(r)}{r.note ? `. ${r.note}` : ''}
        </div>)}
      </div>
    </div>}
    {status.sources.map(source => {
      const key = source.id, shown = open === key, before = importedBefore(source);
      // a source with nothing wubble can take says why on its row (an Arc sidebar it cannot read)
      const none = source.items.every(i => i.why) ? source.items[0]?.why : undefined;
      const chosen = source.items.filter(i => !i.why && !off[itemKey(key, i.id)]).map(i => i.id);
      return <div key={key} data-source={sourceName(source)}>
        <div class={`st-row tap ${shown ? 'on' : ''}`} onClick={e => { if (!(e.target as HTMLElement).closest('button')) setOpen(shown ? null : key); }}>
          <div class="st-row-text">
            <div class="st-row-title">{sourceName(source)}</div>
            <div class="st-row-note st-import-path">{source.path}</div>
            {before && <div class="st-row-note">{before}</div>}
            {none && <div class="st-row-note">{none}</div>}
          </div>
          <div class="st-row-ctl"><button class="tp-btn wb-press" aria-expanded={shown} onClick={() => setOpen(shown ? null : key)}>
            <span class="tp-btn-body ghost">{shown ? 'Close' : 'Choose'}</span>
          </button></div>
        </div>
        <Fold open={shown}>
          <div class="st-import-items">
            {source.items.map(item => {
              const id = itemKey(key, item.id), on = !item.why && !off[id];
              return <div key={item.id} class={`st-row ${item.why ? '' : 'tap'}`} onClick={item.why ? undefined : e => { if (!(e.target as HTMLElement).closest('button')) setOff({ ...off, [id]: on }); }}>
                <div class="st-row-text">
                  <div class="st-row-title">{ITEMS[item.id].title}</div>
                  {item.why && <div class="st-row-note">{item.why}</div>}
                </div>
                <div class="st-row-ctl">{item.why
                  ? <span class="st-quiet st-import-off">Not available</span>
                  : <Toggle size="sm" on={on} onChange={v => setOff({ ...off, [id]: !v })} label={ITEMS[item.id].title} />}</div>
              </div>;
            })}
            <div class="st-row st-import-go">
              <button class="tp-btn wb-press" disabled={running || !chosen.length} onClick={() => request('import.run', { source: source.id, items: chosen }).catch(() => {})}>
                <span class="tp-btn-body pri">Import</span>
              </button>
            </div>
          </div>
        </Fold>
      </div>;
    })}
  </div>;
}

/* ───────────────────────────── extensions ───────────────────────────── */

/** The installed extensions, a row each (0.6.6's: name and version, what it may do, Options, Remove, its switch), and
 *  under each its "Allow in private windows" row (Chrome's "Allow in Incognito"). The search finds them by name. */
function ExtensionsCard({ installed, q }: { installed: Installed; q: string }) {
  const ask = (op: string, args: object) => request(op, args).catch(() => {});
  return <div class="st-card">
    {installed.list.map(e => {
      const def: RowDef = { id: `ext-${e.id}`, sec: 'extensions', title: `${e.name} ${e.version}`, find: 'extension' };
      const flip = e.locked ? undefined : () => ask('extensions.enable', { id: e.id, on: !e.enabled });
      const priv = { id: `ext-private-${e.id}`, sec: 'extensions', title: 'Allow in private windows', find: e.name } satisfies RowDef;
      return <div key={e.id} data-extension={e.name}>
        <Row def={def} q={q} onFlip={flip}
          note={e.permissions.length ? e.permissions.join(' · ') : 'Asks for nothing beyond its own pages.'}>
          {e.options && <button class="tp-btn wb-press" disabled={!e.enabled} onClick={() => ask('extensions.options', { id: e.id })}><span class="tp-btn-body ghost">Options</span></button>}
          {!e.locked && <button class="tp-btn wb-press" aria-label={`Remove ${e.name}`} onClick={() => ask('extensions.remove', { id: e.id })}><span class="tp-btn-body ghost">Remove</span></button>}
          <Toggle size="sm" on={e.enabled} onChange={() => flip?.()} label={`${e.enabled ? 'Turn off' : 'Turn on'} ${e.name}`} />
        </Row>
        {e.canPrivate && <Row def={priv} q={q} onFlip={() => ask('extensions.private', { id: e.id, on: !e.private })}
          note={e.private ? 'It runs in private windows too.' : 'It does not run in private windows.'}>
          <Toggle size="sm" on={e.private} onChange={v => ask('extensions.private', { id: e.id, on: v })} label={`Allow ${e.name} in private windows`} />
        </Row>}
      </div>;
    })}
  </div>;
}

/* ───────────────────────────── spaces ───────────────────────────── */

/** 0.6.6's Spaces group: a row for each Space (its icon, its name; the agent's says so), the picked one open under it
 *  with the editor (browser/space-edit.tsx). The store's actions go through the settings page's own channel. */
function SpacesCard({ list, q }: { list: Editable[]; q: string }) {
  const [picked, setPicked] = useState<number | null>(null);
  const ops = (id: number): SpaceOps => {
    const send = (action: object) => request('settings.dispatch', { action }).catch(() => {});
    return {
      rename: name => send({ type: 'RenameSpace', space: id, name }),
      icon: icon => send({ type: 'SetSpaceIcon', space: id, icon }),
      edit: edit => send({ type: 'EditSpaceTheme', space: id, edit }),
      remove: () => send({ type: 'DeleteSpace', space: id }),
    };
  };
  return <div class="st-card">
    {list.map(sp => {
      const def: RowDef = { id: `space-${sp.id}`, sec: 'spaces', title: sp.name, find: 'space' };
      const shown = picked === sp.id;
      return <div key={sp.id} data-space={sp.name} style={{ '--tp-accent': sp.accent }}>
        <Row def={def} q={q} on={shown} onFlip={() => setPicked(shown ? null : sp.id)} lead={<span class="st-space-glyph"><SpaceGlyph icon={sp.icon} /></span>}
          note={sp.agent ? 'Made by an agent session' : undefined}>
          <button class="tp-btn wb-press" aria-expanded={shown} onClick={() => setPicked(shown ? null : sp.id)}><span class="tp-btn-body ghost">{shown ? 'Close' : 'Edit'}</span></button>
        </Row>
        <Fold open={shown}><SpaceEdit sp={sp} ops={ops(sp.id)} last={list.length < 2} /></Fold>
      </div>;
    })}
  </div>;
}

/* ───────────────────────────── page ───────────────────────────── */

// @source settings-page
export function SettingsPage() {
  const scroll = useContext(ScrollCtx);
  const st = page.value;
  const cur: Saved | undefined = st.sidebar && st.sleep && st.appearance && st.agents && st.archive && st.boosting !== undefined && st.sponsor && st.pagetools && st.media && st.browse && st.update && st.warn_quit !== undefined
    ? { sidebar: st.sidebar, sleep: st.sleep, appearance: st.appearance, agents: st.agents, archive: st.archive, boosting: st.boosting, sponsor: st.sponsor, pagetools: st.pagetools, media: st.media, browse: st.browse, update: st.update, warn_quit: st.warn_quit } : undefined;
  const [q, setQ] = useState('');
  const [active, setActive] = useState<SecId>('general');
  const [focused, setFocused] = useState(false);
  const root = useRef<HTMLDivElement>(null), side = useRef<HTMLDivElement>(null), pin = useRef<HTMLDivElement>(null), search = useRef<HTMLInputElement>(null);
  const secEls = useRef<Partial<Record<SecId, HTMLElement | null>>>({});

  const set = <K2 extends Key>(k: K2, v: Parameters<(typeof SETTINGS)[K2]['put']>[1]) => {
    if (cur) save((SETTINGS[k].put as (s: Saved, v: unknown) => Saved)(cur, v), [k]);
  };
  const value = (k: Key): unknown => cur && SETTINGS[k].get(cur);
  const dflt = (k: Key): unknown => st.defaults && SETTINGS[k].get(st.defaults);

  // which rows and sections the search leaves open
  const open = useMemo(() => {
    const o: Record<string, boolean> = {};
    for (const s of SECTIONS) o[s.id] = ROWS.some(r => r.sec === s.id && matches(r, q));
    return o;
  }, [q]);
  const shown = ROWS.filter(r => matches(r, q)).length;
  const changed = (sec: SecId) => [...new Set(ROWS.filter(r => r.sec === sec && r.key).map(r => r.key!))].filter(k => !same(value(k), dflt(k)));
  const reset = (sec: SecId) => {
    const keys = changed(sec);
    const defaults = st.defaults;
    if (!cur || !defaults) return;
    save(keys.reduce((s, k) => (SETTINGS[k].put as (s: Saved, v: unknown) => Saved)(s, SETTINGS[k].get(defaults)), cur), keys);
  };

  // ── pinning + scroll spy, from the scroll view's own position ──
  const geo = useRef({ tops: [] as [SecId, number][], top0: 0, colH: 0, pinH: 0, wide: true });
  const lock = useRef<null | { id: SecId; y: number; arrived: boolean; until: number }>(null);
  const activeRef = useRef(active); activeRef.current = active;
  const measure = () => {
    const inner = root.current?.closest('.wb-scroll-in') as HTMLElement | null;
    if (!inner || !side.current || !pin.current) return;
    const base = inner.getBoundingClientRect().top;
    const g = geo.current;
    g.wide = (root.current!.offsetWidth ?? 0) >= 760;
    g.top0 = side.current.getBoundingClientRect().top - base;
    g.colH = side.current.offsetHeight; g.pinH = pin.current.offsetHeight;
    g.tops = SECTIONS.filter(s => open[s.id] && secEls.current[s.id]).map(s => [s.id, secEls.current[s.id]!.getBoundingClientRect().top - base]);
  };
  const onScroll = (y: number) => {
    const g = geo.current;
    if (pin.current) pin.current.style.transform = g.wide ? `translate3d(0,${clamp(y + 24 - g.top0, 0, Math.max(0, g.colH - g.pinH)).toFixed(2)}px,0)` : '';
    if (!g.tops.length) return;
    let cur = g.tops[0][0];
    for (const [id, t] of g.tops) if (t <= y + 140) cur = id;
    if (scroll && scroll.max() > 0 && y >= scroll.max() - 2) cur = g.tops[g.tops.length - 1][0];
    // a section picked in the nav holds the indicator: on the way there, and after, until you scroll yourself
    const L = lock.current;
    if (L) {
      if (!L.arrived) { if (Math.abs(y - L.y) < 1) L.arrived = true; else if (performance.now() > L.until) lock.current = null; }
      else if (Math.abs(y - L.y) > 4) lock.current = null;
      if (lock.current) cur = L.id;
    }
    if (cur !== activeRef.current) { activeRef.current = cur; setActive(cur); }
  };
  useLayoutEffect(() => {
    measure();
    const ro = new ResizeObserver(() => { measure(); onScroll(scroll?.y() ?? 0); });
    if (root.current) ro.observe(root.current);
    const off = scroll?.on(onScroll);
    return () => { ro.disconnect(); off?.(); };
  }, [open]);
  const goTo = (id: SecId) => {
    measure();
    const t = geo.current.tops.find(x => x[0] === id)?.[1] ?? 0;
    const y = clamp(t - 24, 0, scroll?.max() ?? 0);
    lock.current = { id, y, arrived: false, until: performance.now() + 1500 };
    setActive(id); activeRef.current = id;
    if (scroll) scroll.to(y); else secEls.current[id]?.scrollIntoView();
  };
  // typing starts from the top, so the first match is in view
  useEffect(() => { if (q && scroll && scroll.y() > 0) scroll.to(0); }, [q]);
  // the host looks for browsers to import from when the Import section first comes into view (then only which profiles
  // each has; nothing is imported before the user chooses)
  useEffect(() => {
    const sec = secEls.current.import;
    if (!sec) return;
    const seen = new IntersectionObserver(entries => {
      if (!entries.some(e => e.isIntersecting)) return;
      seen.disconnect();
      request('import.detect').catch(() => {});
    });
    seen.observe(sec);
    return () => seen.disconnect();
  }, []);

  // chrome://wubble-settings/#extensions (the extensions popover's Manage) opens at that section, once it has its rows
  const loaded = !!st.extensions;
  useEffect(() => {
    const id = location.hash.slice(1) as SecId;
    if (loaded && SECTIONS.some(sec => sec.id === id)) requestAnimationFrame(() => goTo(id));
  }, [loaded]);

  // ── controls, by row id ──
  const seg = (id: string, label: string, items: { id: string; label: string; accent?: string }[], v: string, on: (x: string) => void) =>
    <Segmented class="st-seg" label={label} value={v} onChange={on} items={items} key={id} />;

  const mcp = st.mcp, command = mcp?.command ?? [];
  const copyButton = (text: string, ghost = false) => <button class="tp-btn wb-press" disabled={!text} onClick={() => copy(text)}>
    <span class={`tp-btn-body ${ghost ? 'ghost' : 'wb-thin wb-film'}`}>{ghost ? 'Copy entry' : 'Copy'}</span>
  </button>;
  // each agent app found here: a row under Agent apps (0.6.6's, for an app wubble does not write)
  const apps = mcp?.apps ?? [], hosting = !!value('mcp');
  const appRows: RowDef[] = apps.map(a => ({ id: `mcp-app-${a.id}`, sec: 'agents', title: a.name, note: appNote(a, hosting), find: 'mcp agent app' }));
  const dispatchApp = (type: 'AgentAppAdd' | 'AgentAppRemove', id: string) => dispatch({ type, id });
  // the routes, a row each, then the new rule; with containers on, a row per Space for its container
  const routes = st.routes ?? [], spaceList = st.spaces ?? [];
  const [draft, setDraft] = useState<Route>({ pattern: '', matching: 'Contains', space: 0 });
  const draftSpace = spaceList.some(x => x.id === draft.space) ? draft.space : spaceList[0]?.id;
  const spaceName = (id: number) => spaceList.find(x => x.id === id)?.name ?? '';
  const sites = { sec: 'general', group: 'Sites and Spaces' } as const;
  const routeRows: RowDef[] = [
    ...routes.map((x, i): RowDef => ({ ...sites, id: `route-${i}`, title: x.pattern, find: `route rule ${spaceName(x.space)}` })),
    { ...sites, id: 'route-new', title: 'New rule', find: 'route rule add' },
  ];
  const containerRows: RowDef[] = st.containers ? spaceList.map(x => ({ ...sites, id: `container-${x.id}`, title: x.name, find: 'container space' })) : [];
  const more: Record<string, RowDef[]> = { 'mcp-apps': appRows, routes: routeRows, containers: containerRows };
  const control = (r: RowDef): { lead?: ComponentChildren; ctl?: ComponentChildren; flip?: () => void; note?: string } => {
    if (r.id === 'mcp') {
      const on = !!value('mcp');
      return { ctl: <Toggle size="sm" on={on} onChange={v => set('mcp', v)} label={r.title} />, flip: () => set('mcp', !on), note: mcp?.status };
    }
    if (r.id.startsWith('mcp-app-')) {
      const a = apps.find(x => `mcp-app-${x.id}` === r.id);
      if (!a) return {};
      const entry = copyButton(command.length ? entryOf(command) : '', true);
      // an app wubble writes: Remove while its entry is wubble's, Add when it is not there (and not someone else's)
      const button = (label: string, type: 'AgentAppAdd' | 'AgentAppRemove') =>
        <button class="tp-btn wb-press" onClick={() => dispatchApp(type, a.id)}><span class="tp-btn-body ghost">{label}</span></button>;
      return { ctl: !a.writable ? entry : a.added ? button('Remove', 'AgentAppRemove') : a.foreign ? undefined : button('Add', 'AgentAppAdd') };
    }
    if (r.id.startsWith('route-') && r.id !== 'route-new') {
      const i = Number(r.id.slice('route-'.length)), x = routes[i];
      return {
        note: `${MATCHING.find(m => m.id === x.matching)?.label} · opens in ${spaceName(x.space)}`,
        ctl: <button class="tp-btn wb-press" aria-label={`Remove the rule for ${x.pattern}`} onClick={() => dispatch({ type: 'SetRoutes', routes: routes.filter((_, j) => j !== i) })}>
          <span class="tp-btn-body ghost">Remove</span>
        </button>,
      };
    }
    if (r.id.startsWith('container-')) {
      const x = spaceList.find(y => `container-${y.id}` === r.id)!;
      const items = [{ id: '', label: 'None' }, ...(st.containers ?? []).map(c => ({ id: c.id, label: c.name }))];
      return { ctl: seg(r.id, `${x.name}’s container`, items, x.container, container => dispatch({ type: 'SetSpaceContainer', space: x.id, container })) };
    }
    if (r.id === 'autopip') {
      // Chrome's setting, not the store's: the page reads it again once changed
      const on = !!st.autoPip, flip = () => request('pip.auto', { on: !on }).then(() => request<SettingsState>('page.state')).then(next => { page.value = next; }).catch(() => {});
      return { ctl: <Toggle size="sm" on={on} onChange={flip} label={r.title} />, flip };
    }
    if (r.href) return { ctl: <a class="tp-btn wb-press" href={r.href}><span class="tp-btn-body wb-thin wb-film">Open</span></a> };
    if (r.kind === 'toggle') {
      const k = r.key as 'breathe' | 'calm' | 'boosting' | 'sponsor' | 'mediaOn' | 'askQuality' | 'youtube' | 'peek' | 'fullUrls' | 'keepPinned' | 'videoControls' | 'readerDetect' | 'updates' | 'warnQuit' | 'selectionTint' | 'pageColour', on = !!value(k);
      // SponsorBlock's data asks for its attribution beside the setting
      const note = k === 'sponsor' && st.sponsorAttribution ? `${r.note} ${st.sponsorAttribution}.` : undefined;
      return { ctl: <Toggle size="sm" on={on} onChange={v => set(k, v)} label={r.title} />, flip: () => set(k, !on), note };
    }
    if (r.id.startsWith('kbd-')) return { ctl: <span class="st-keys">{KBD[r.id].split(/\s{2}/).map((combo, i) => <span key={i} class="st-combo">{combo.split(' ').map(k => <kbd key={k}>{k}</kbd>)}</span>)}</span> };
    switch (r.id) {
      case 'pageTheme': return { ctl: cur && seg(r.id, r.title, [{ id: 'auto', label: 'Auto' }, { id: 'dark', label: 'Dark' }, { id: 'light', label: 'Light' }], cur.pagetools.theme, x => set('pageTheme', x as PageToolPrefs['theme'])) };
      case 'shotOutput': return { ctl: cur && seg(r.id, r.title, [{ id: 'both', label: 'Both' }, { id: 'file', label: 'Downloads' }, { id: 'clipboard', label: 'Clipboard' }], cur.pagetools.shot, x => set('shotOutput', x as PageToolPrefs['shot'])) };
      case 'quality': return { ctl: cur && seg(r.id, r.title, (st.qualities ?? []).map(id => ({ id, label: id[0].toUpperCase() + id.slice(1) })), cur.media.quality, x => set('quality', x)) };
      case 'minBytes': return { ctl: cur && seg(r.id, r.title, MIN_BYTES, String(cur.media.min_bytes), x => set('minBytes', Number(x))) };
      case 'saveDir': return { ctl: cur && <>
        <label class="st-search wb-thin wb-film">
          <input type="text" value={cur.media.save_dir} placeholder="Downloads" aria-label={r.title} spellcheck={false}
            onChange={e => set('saveDir', e.currentTarget.value)} />
        </label>
        <button class="tp-btn wb-press" aria-label="Choose the folder" onClick={() => request('media.folder', {}).catch(() => {})}>
          <span class="tp-btn-body wb-thin wb-film">Choose…</span>
        </button>
      </> };
      case 'motion': return { ctl: cur && seg(r.id, r.title, MOTION, cur.browse.motion, x => set('motion', x as BrowsePrefs['motion'])) };
      case 'contrast': return { ctl: cur && seg(r.id, r.title, CONTRAST, cur.browse.contrast, x => set('contrast', x as BrowsePrefs['contrast'])) };
      case 'hints': return { ctl: cur && seg(r.id, r.title, HINTS, cur.pagetools.hints, x => set('hints', x)) };
      case 'historyDays': return { ctl: cur && seg(r.id, r.title, HISTORY, cur.browse.history_days === null ? 'never' : String(cur.browse.history_days), x => set('historyDays', x === 'never' ? null : Number(x))) };
      case 'neverSleep': return { ctl: cur && <SiteList sites={cur.browse.never_sleep} label={r.title} onAdd={site => set('neverSleep', [...cur.browse.never_sleep, site])} onRemove={site => set('neverSleep', cur.browse.never_sleep.filter(x => x !== site))} /> };
      case 'videoHidden': return { ctl: <SiteList sites={st.video?.hidden ?? []} label={r.title} onRemove={site => request('settings.dispatch', { action: { type: 'ShowVideoSite', site } }).catch(() => {})} />, note: st.video?.hidden.length === 0 ? 'None: the controls show on every site.' : undefined };
      case 'sidebar': return { ctl: cur && seg(r.id, r.title, [{ id: 'Extended', label: 'Full' }, { id: 'Rail', label: 'Icons' }, { id: 'Hidden', label: 'Hidden' }], cur.sidebar.mode, x => set('sidebar', x as Saved['sidebar']['mode'])) };
      case 'touch': return { ctl: cur && seg(r.id, r.title, [{ id: 'Auto', label: 'Auto' }, { id: 'Touch', label: 'Always' }, { id: 'Mouse', label: 'Never' }], cur.appearance.touch, x => set('touch', x as Saved['appearance']['touch'])) };
      case 'scheme': return { ctl: cur && seg(r.id, r.title, [{ id: 'System', label: 'System' }, { id: 'Light', label: 'Light' }, { id: 'Dark', label: 'Dark' }], cur.appearance.scheme, x => set('scheme', x as Saved['appearance']['scheme'])) };
      case 'freeze': case 'discard': {
        const k = r.id;
        return { ctl: cur && seg(r.id, r.title, DELAYS[k], delayId(SETTINGS[k].get(cur)), x => set(k, delayOf(x))) };
      }
      case 'archive': return { ctl: cur && seg(r.id, r.title, ARCHIVE, cur.archive.after, x => set('archive', x as ArchiveAfter)) };
      case 'route-new': {
        const pattern = draft.pattern.trim();
        const add = () => {
          if (!pattern || draftSpace === undefined) return;
          dispatch({ type: 'SetRoutes', routes: [...routes, { ...draft, pattern, space: draftSpace }] });
          setDraft({ ...draft, pattern: '' });
        };
        return { ctl: <>
          <label class="st-search st-route wb-thin wb-film">
            <input type="text" value={draft.pattern} placeholder="github.com" aria-label="Site" spellcheck={false}
              onInput={e => setDraft({ ...draft, pattern: e.currentTarget.value })} onKeyDown={e => { if (e.key === 'Enter') add(); }} />
          </label>
          {seg('route-matching', 'How the address matches', MATCHING, draft.matching, x => setDraft({ ...draft, matching: x as Matching }))}
          {draftSpace !== undefined && seg('route-space', 'Space', spaceList.map(x => ({ id: String(x.id), label: x.name })), String(draftSpace), x => setDraft({ ...draft, space: Number(x) }))}
          <button class="tp-btn wb-press" disabled={!pattern || draftSpace === undefined} onClick={add}><span class="tp-btn-body pri">Add</span></button>
        </> };
      }
      case 'containers': return st.containers
        ? { note: 'Each Space keeps its tabs’ cookies and site data in its container, apart from the others. A tab that moves in loads its page again.' }
        : { note: 'Keep a Space’s cookies and site data apart from the others’. Chromium’s flag page turns containers on, and asks for a restart.',
            ctl: <a class="tp-btn wb-press" href="chrome://flags/#helium-containers"><span class="tp-btn-body wb-thin wb-film">Open</span></a> };
      case 'update-status': {
        const status = st.updateStatus ?? { state: 'Idle' }, on = !!value('updates');
        const text = (UPDATE_TEXT[status.state] as (s: UpdateStatus) => string)(status);
        const button = UPDATE_BUTTON[status.state] ?? CHECK_NOW;
        // "Check now" asks only while checks are on, and not twice at once
        const idle = button === CHECK_NOW && (!on || status.state === 'Checking');
        return { note: !on && status.state === 'Idle' ? 'Checks are off.' : text, ctl: <>
          {st.wubbleVersion && <span class="st-quiet wb-num">{st.wubbleVersion}</span>}
          <button class="tp-btn wb-press" aria-label={button.label} disabled={idle} onClick={() => dispatch({ type: button.type })}>
            <span class="tp-btn-body wb-thin wb-film">{button.label}</span>
          </button>
        </> };
      }
      case 'version': return { lead: <span class="st-mark"><Mark size={size.row} /></span>, ctl: st.version && <span class="st-quiet wb-num">Chromium {st.version}</span> };
      case 'import-found': {
        const detecting = st.import?.detection === 'detecting', none = st.import?.detection === 'ready' && !st.import.sources.some(s => !s.picked);
        return { ctl: <>
          {(detecting || none) && <span class="st-quiet st-import-off">{detecting ? 'Looking…' : 'None found'}</span>}
          <button class="tp-btn wb-press" disabled={detecting} onClick={() => request('import.detect').catch(() => {})}><span class="tp-btn-body ghost">Look again</span></button>
        </> };
      }
      case 'mcp-apps': return { note: !mcp?.apps ? 'Looking…' : apps.length
        ? 'Turning hosting on adds Wubble to the apps found here that it writes; Remove takes it out, and it stays out.'
        : 'No agent app found on this computer: copy the entry below into yours.' };
      case 'mcp-command': return { ctl: copyButton(shellLine(command)), note: shellLine(command) };
      case 'mcp-entry': return { ctl: copyButton(command.length ? entryOf(command) : ''), note: command.length ? entryOf(command) : '' };
      case 'ext-install': return { ctl: <>
        {st.extensions?.notice && <span class="st-quiet st-import-off">{st.extensions.notice}</span>}
        {(['file', 'folder'] as const).map(picker => <button key={picker} class="tp-btn wb-press" aria-label={picker === 'file' ? 'Install from a .crx file' : 'Install an unpacked extension'}
          onClick={() => request('extensions.install', { picker }).catch(() => {})}>
          <span class="tp-btn-body wb-thin wb-film">{picker === 'file' ? 'File…' : 'Folder…'}</span>
        </button>)}
      </> };
      case 'import-pick': return { ctl: <>
        {st.import?.notice && <span class="st-quiet st-import-off">{st.import.notice}</span>}
        {(['file', 'folder'] as const).map(picker => <button key={picker} class="tp-btn wb-press" onClick={() => request('import.choose', { picker }).catch(() => {})}>
          <span class="tp-btn-body wb-thin wb-film">{picker === 'file' ? 'File…' : 'Folder…'}</span>
        </button>)}
      </> };
    }
    return {};
  };

  const accent = st.space?.theme.accent ?? spaces[0].accent;
  return <div ref={root} class="wb tp-page st-page" style={pageVars(accent)}>
    <div class="st-grid">
      <aside class="st-side" ref={side}>
        <div class="st-pin" ref={pin}>
          <h1 class="wb-display">Settings</h1>
          <label class={`st-search wb-thin wb-film ${focused || q ? 'wb-on' : ''}`}>
            <Icon name="search" />
            <input ref={search} type="search" placeholder="Search settings" value={q} aria-label="Search settings" spellcheck={false}
              onInput={e => setQ(e.currentTarget.value)} onFocus={() => setFocused(true)} onBlur={() => setFocused(false)}
              onKeyDown={e => { if (e.key === 'Escape' && q) { e.preventDefault(); e.stopPropagation(); setQ(''); } }} />
            <button class={`st-clear wb-press ${q ? 'on' : ''}`} aria-label="Clear search" tabIndex={q ? 0 : -1} onClick={() => { setQ(''); search.current?.focus(); }}>
              <Icon name="close" />
            </button>
          </label>
          <div class="st-count" aria-live="polite"><Swap k={q ? shown : 'all'}>{q ? (shown ? `${shown} ${shown === 1 ? 'setting' : 'settings'}` : 'No matches') : ' '}</Swap></div>
          <Nav active={active} open={open} onPick={goTo} />
          <PageNav q={q} />
        </div>
      </aside>

      <main class="st-main">
        {SECTIONS.map(sec => {
          const ch = changed(sec.id).length > 0;
          return <section key={sec.id} ref={el => { secEls.current[sec.id] = el; }} class="st-sec" aria-label={sec.title}>
            <Fold open={open[sec.id]}>
              <header class="st-sec-head">
                <h2><Hl text={sec.title} q={q} /></h2>
                <button class={`st-reset wb-press ${ch ? 'on' : ''}`} tabIndex={ch ? 0 : -1} aria-hidden={ch ? undefined : true} onClick={() => reset(sec.id)}>Reset</button>
              </header>
              <div class="st-sec-body">
                {groupsOf(sec.id).map(g => <Fold key={g.name} open={g.rows.some(r => matches(r, q))}>
                  {g.name && <h3 class="st-group"><Hl text={g.name} q={q} /></h3>}
                  <div class="st-card">
                    {g.rows.flatMap(r => [r, ...(more[r.id] ?? [])]).map(r => {
                      const c = control(r);
                      return <Row key={r.id} def={r} q={q} onFlip={c.flip} lead={c.lead} note={c.note ?? r.note}>{c.ctl}</Row>;
                    })}
                  </div>
                </Fold>)}
                {sec.id === 'import' && st.import && (st.import.sources.length > 0 || st.import.job.phase !== 'idle') && <ImportCard status={st.import} />}
                {sec.id === 'spaces' && st.spaces && st.spaces.length > 0 && <SpacesCard list={st.spaces} q={q} />}
                {sec.id === 'extensions' && st.extensions && st.extensions.list.length > 0 && <ExtensionsCard installed={st.extensions} q={q} />}
              </div>
            </Fold>
          </section>;
        })}
        <Fold open={!!q && !shown} class="st-empty-fold">
          <div class="st-empty">
            <p>Nothing matches “{q}”.</p>
            <button class="tp-btn wb-press" onClick={() => { setQ(''); search.current?.focus(); }}><span class="tp-btn-body ghost">Clear search</span></button>
          </div>
        </Fold>
      </main>
    </div>
  </div>;
}
