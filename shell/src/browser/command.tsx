// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/command.tsx. Part of wubble, GPL-3.0-only.
//
// Changed: the bar lives in TOP (chrome://wubble/overlay.html), over the page, and its life is the host's overlay
// state machine (the store's surface phases, driven by ../overlay.tsx): it leaves when the host says closing (Escape and
// Ctrl K are the host's; the scrim and a pick ask with overlay.close). Rows: the Space's other rows, then Chrome's
// suggestions for what you typed where the design has its sites (the host's omnibox: history, bookmarks, shortcuts,
// built-in pages, searches; one already open here is offered as its row), then "Open beside…" and the store's commands
// (a new Space, pin, essentials, a new folder, the sidebar's modes), each a store action. A pick opens through the
// store in the bar's mode (here, a new row, beside: OPEN). Until Chrome's answer for the text arrives, the text itself
// is the row (an address or a search, as Chrome reads it).
// The split rows are the design's: the next tab beside, "Open beside…", and (focused in a split) out of it, which the
// store runs at once (the design's carries the pane shut on its seam: that spring is BOTTOM's).
// The design's wubble:// page rows are wubble's pages (model.ts PAGES: the start page, Settings); the bar starts with
// the text it was opened with (`q`: typing on the start page).
// Left out until their pieces land: reopen, view source, the thinking beam (WebGL); the microphone, the voice glow
// and the show-code button are left out by decision (docs/decisions.md, "Start page voice and code buttons left out").
/**
 * The command bar: Thick glass that grows out of whatever opened it (the address bar, New tab) and shrinks back
 * into it on exit, 20% faster. Rows stagger 30 ms.
 */
import type { ComponentChildren, RefObject } from 'preact';
import { signal } from '@preact/signals';
import { useEffect, useMemo, useRef, useState } from 'preact/hooks';
import { on, request } from '../bridge';
import { motion, size, space } from '../core/tokens';
import { K, Loop, Stretch, spring, squashOf, step } from '../core/physics';
import { act, address, addressOf, current, OPEN, PAGE_TITLES, PAGE_URLS, splitShown, type Command, type PageId, type SidebarMode, type State, type Store } from './model';
import { Favicon, Icon, faviconOf } from './icons';
import { titleOf } from './tabs';
import { pageInfo } from './site';

/** `stay`: the bar stays open after it runs. `after`: it runs once the bar has gone (a Chrome bubble it opens would
 *  close as the bar's going gives the focus back to the page). */
interface Item { key: string; label: string; hint: string; icon: ComponentChildren; run(): unknown; stay?: boolean; after?: boolean }

// @source command-bar
export const CMD = { in: motion.dropdown.in, out: motion.dropdown.out, from: motion.dropdown.from, stagger: motion.overlap.stagger, rows: 7 } as const;

/** The command bar's own rows: [label, icon, what it does, whether it runs once the bar has gone]. */
const COMMANDS: [string, string, (s: State) => unknown, boolean?][] = [
  ['New space', 'space', act.newSpace],
  ['Pin or unpin tab', 'pin', act.pin],
  ['Add tab to essentials', 'pin', act.essential],
  ['New folder', 'folder', act.newFolder],
  ['Copy link', 'link', act.copyLink],
  // wubble 0.6.6's command-bar actions (tidy.rs)
  ['Tidy tabs by site', 'folder', act.tidy],
  ['Undo tidy tabs', 'folder', act.undoTidy],
  ['Close duplicate tabs', 'duplicate', act.dedupe],
  ['Mute tab', 'muted', s => { const tab = current(s).tab; if (tab) act.mute(tab); }],
  ['New Boost for this site', 'sparkle', act.newBoost],
  ['Stop all agents', 'agent', act.stopAgents],
  // Chrome's page info, as from the address field's site icon (./site.ts)
  ['Site information', 'lock', pageInfo, true],
  ...([['Sidebar: icons only', 'rail', 'rail'], ['Sidebar: hide', 'sidebar', 'hidden'], ['Sidebar: full', 'sidebar', 'extended']] as const)
    .map(([label, icon, mode]): [string, string, (s: State) => unknown] => [label, icon, () => act.sidebar(mode as SidebarMode)]),
  // wubble 0.6.6's page tools (crates/wubble-core/src/action.rs ActionInfo titles), on the selected page
  ...([['Dark mode for this site', 'bubble', 'CycleTheme'], ['Link hints', 'touch', 'Hints'], ['Reader mode', 'book', 'Reader'],
    ['Screenshot of a region', 'expand', { Shot: 'Region' }], ['Screenshot of the visible page', 'eye', { Shot: 'Visible' }],
    ['Screenshot of the full page', 'expand', { Shot: 'FullPage' }]] as const)
    .map(([label, icon, tool]): [string, string, (s: State) => unknown] => [label, icon, s => act.tool(s, tool)]),
];

/** Chrome's own commands the bar offers, as the host's `cmd.*` ops run them (host_view.cc kChromeCommands), each once the
 *  bar has gone (a bubble or dialog it opens would close as the bar's going gives the focus back to the page): [label,
 *  icon, op, what else finds it]; the accelerator shown is Chrome's own (the host's cmd.accelerators). */
const CHROME: [string, string, string, string][] = [
  ['Reload', 'reload', 'tab.reload', 'refresh'],
  ['Empty cache and hard reload', 'reload', 'cmd.hard-reload', 'refresh clear cache'],
  ['Duplicate tab', 'duplicate', 'cmd.duplicate', 'clone copy'],
  ['New private window', 'shield', 'cmd.private', 'incognito private browsing'],
  ['Home', 'home', 'cmd.home', 'start page'],
  ['Bookmark this page', 'star', 'cmd.bookmark', 'favourite save'],
  ['Save page as', 'download', 'cmd.save', 'download html file keep offline'],
  ['Open file', 'open', 'cmd.open-file', 'local disk html pdf image browse'],
  ['Print', 'book', 'cmd.print', 'pdf paper'],
  ['Find in page', 'search', 'cmd.find', 'search text'],
  ['View page source', 'code', 'cmd.view-source', 'html'],
  ['Console in developer tools', 'code', 'cmd.console', 'devtools log errors inspect'],
  ['Clear browsing data', 'shield', 'cmd.clear-data', 'cookies cache history forget privacy delete'],
  ['Caret browsing', 'keyboard', 'cmd.caret', 'cursor keyboard select text accessibility'],
  ['Minimize window', 'minus', 'cmd.minimize', 'hide taskbar'],
  // the hidden app menu's
  ['Translate this page', 'globe', 'cmd.translate', 'language'],
  ['Cast…', 'play', 'cmd.cast', 'chromecast screen tv'],
  ['QR code for this page', 'link', 'cmd.qr', 'share'],
  ['Install app', 'puzzle', 'cmd.install', 'pwa web app'],
  ['Create shortcut…', 'pin', 'cmd.shortcut', 'desktop launcher app'],
  ['Help', 'sparkle', 'cmd.help', 'support'],
];

/** Chrome's suggestions (the host's `suggestions` event): list `id`, for `text`. Kept here, across bars: a list is the
 *  current bar's only while its text is the bar's. */
interface Match { type: string; contents: string; description: string; url: string; engine: string }
const suggestions = signal<{ id: number; text: string; matches: Match[] }>({ id: 0, text: '', matches: [] });
on<typeof suggestions.value>('suggestions', list => { suggestions.value = list; });

/** Chrome's match types (components/omnibox AutocompleteMatchType) as the design's rows: a search (the search glyph,
 *  the query, the engine) or, any other type, a site (its favicon, its title, its address as the hint). */
const SEARCHES = new Set(['search-what-you-typed', 'search-history', 'search-suggest', 'search-suggest-entity',
  'search-suggest-infinite', 'search-suggest-personalized', 'search-suggest-profile', 'search-other-engine']);
const ROWS = {
  search: (m: Match) => ({ label: m.contents, hint: m.engine ? `Search ${m.engine}` : 'Search', icon: <Icon name="search" /> }),
  site: (m: Match) => {
    const a = address(m.url), at = a.host + a.path;
    return { label: m.description || at, hint: at, icon: <Favicon tab={{ favicon: faviconOf(m.url) }} /> };
  },
};

/** `leaving`: the host is closing the overlay. `onDone`: an entrance or exit animation finished. `content`: the page's
 *  rect in the window, where TOP lays the bar. */
export function CommandBar({ store, command, leaving, bar, content, onDone }: {
  store: Store; command: Partial<Command>; leaving: boolean; bar: RefObject<HTMLDivElement>; content: { x: number; y: number; height: number }; onDone(): void;
}) {
  const s = store.state.value;
  const input = useRef<HTMLInputElement>(null);
  // wubble 0.6.6's address (Ctrl+L, host.rs open_bar on the URL): over a web page the field opens on its address, all of
  // it selected, so typing replaces it and Ctrl+C copies it; untouched, it asks for nothing (the rows of an empty field,
  // under a Copy link row)
  const [url] = useState(() => {
    const tab = current(s).tab;
    return (command.mode ?? 'here') === 'here' && !command.q && tab?.url.startsWith('http') ? tab.url : '';
  });
  const [q, setQ] = useState(command.q || url);
  const untouched = !!url && q === url;
  const text = untouched ? '' : q;
  const [sel, setSel] = useState(0);
  // "Open beside…" turns this bar's picks to the split; otherwise the mode is what opened it (a key may change it)
  const [beside, setBeside] = useState(false);
  const mode: Command['mode'] = beside ? 'split' : command.mode ?? 'here';
  const found = suggestions.value;
  // Chrome's accelerator for each of its commands here, as the host reads them (the keys may be rebound)
  const [keys, setKeys] = useState<Record<string, string>>({});
  useEffect(() => { request<Record<string, string>>('cmd.accelerators').then(setKeys, () => {}); }, []);
  // a calculation or a unit conversion, computed by the host (no request leaves the browser)
  const [answer, setAnswer] = useState<{ text: string; kind: string; title: string; copy: string } | null>(null);

  const close = () => request('overlay.close');
  const items = useMemo<Item[]>(() => {
    const t = text.trim().toLowerCase();
    const sp = s.spaces[s.space];
    const out: Item[] = [], offered = new Set<string>();
    if (untouched) out.push({ key: 'copy', label: 'Copy link', hint: url, icon: <Icon name="link" />, run: () => act.copyLink(s) });
    // a calculation first; a conversion goes below the first row
    const math = answer && answer.text === text && answer.kind === 'Math' ? answer : null;
    if (math) out.push({ key: 'answer', label: math.title, hint: 'Copy the answer', icon: <Icon name="plus" />, run: () => navigator.clipboard.writeText(math.copy).catch(() => {}) });
    // a site that is already open is offered once, as its row: this Space's tabs, then every other Space's
    [sp, ...s.spaces.filter(o => o !== sp)].forEach(space => space.items.forEach(item => {
      if (item.kind !== 'row') return;
      const tab = item.tab, label = titleOf(tab);
      if (tab.id !== sp.active && (!t || label.toLowerCase().includes(t) || tab.url.toLowerCase().includes(t))) {
        out.push({ key: `t${tab.id}`, label, hint: space === sp ? 'Switch to tab' : `Switch to tab · ${space.name}`, icon: <Favicon tab={tab} />, run: () => act.pick(s, tab.id) });
        offered.add(tab.url);
      }
    }));
    // a closed tab comes back where it was
    if (t) s.closed.forEach(c => {
      if (offered.has(c.page.url) || !(c.page.title.toLowerCase().includes(t) || c.page.url.toLowerCase().includes(t))) return;
      out.push({ key: `c${c.row}`, label: c.page.title || c.page.url, hint: 'Reopen closed tab', icon: <Favicon tab={{ favicon: faviconOf(c.page.url) }} />, run: () => act.reopen(s, c.row) });
    });
    if (t && found.text === text) {
      found.matches.forEach((m, index) => {
        if (offered.has(m.url)) return;
        const row = ROWS[SEARCHES.has(m.type) ? 'search' : 'site'](m);
        if (!row.label) return;  // a match the shell would show as a blank globe row; index stays the host's
        out.push({ key: `s:${m.url}`, ...row, run: () => request('omnibox.open', { id: found.id, index, mode: OPEN[mode] }) });
      });
    } else if (t) {
      out.push({ key: 'go', label: text.trim(), hint: 'Search or go to address', icon: <Icon name="globe" />, run: () => act.open(text.trim(), mode) });
    }
    (Object.keys(PAGE_TITLES) as PageId[]).forEach(p => {
      if (!t || PAGE_TITLES[p].toLowerCase().includes(t) || p.includes(t)) out.push({ key: p, label: PAGE_TITLES[p], hint: `wubble://${p}`, icon: <Favicon tab={{ favicon: '', url: PAGE_URLS[p] }} />, run: () => act.open(PAGE_URLS[p], mode) });
    });
    if (!beside) {
      const focused = sp.active, split: Item[] = [
        { key: 'next', label: 'Split view with the next tab', hint: '', icon: <Icon name="split" />, run: () => act.splitNext(s) },
        { key: 'beside', label: 'Open beside…', hint: 'Pick a page to show next to this one', icon: <Icon name="split" />, run: () => { setBeside(true); setQ(''); input.current?.focus(); }, stay: true },
        ...(splitShown(sp) && focused !== null ? [{ key: 'unsplit', label: 'Take this page out of the split', hint: 'Or drag its seam to the edge', icon: <Icon name="close" />, run: () => act.unsplit(s, focused) }] : []),
      ];
      out.push(...split.filter(it => !t || it.label.toLowerCase().includes(t)));
    }
    COMMANDS.forEach(([label, icon, run, after]) => { if (untouched && run === act.copyLink) return; if (!t || label.toLowerCase().includes(t)) out.push({ key: label, label, hint: '', icon: <Icon name={icon} />, run: () => run(s), after }); });
    CHROME.forEach(([label, icon, op, words]) => { if (!t || `${label} ${words}`.toLowerCase().includes(t)) out.push({ key: op, label, hint: keys[op] ?? '', icon: <Icon name={icon} />, run: () => request(op), after: true }); });
    // the conversion: under the first row (Chrome's search or address), as 0.6.6 ranked it
    const unit = answer && answer.text === text && answer.kind === 'Unit' ? answer : null;
    if (unit) out.splice(Math.min(1, out.length), 0, { key: 'answer', label: unit.title, hint: 'Copy the answer', icon: <Icon name="arrow" />, run: () => navigator.clipboard.writeText(unit.copy).catch(() => {}) });
    // in-page (over the start page's capsule) the drop hangs under it and .wb-page clips at its
    // bottom: rows past the page would be invisible yet still selectable, so the budget is the
    // space left under the capsule (drop chrome: margin + padding + list padding, in space steps)
    const cap = s.inPage;
    const budget = cap
      ? Math.max(1, Math.min(CMD.rows, Math.floor((content.y + content.height - (cap.y + cap.h) - (3 * space[3] + space[2])) / size.row)))
      : CMD.rows;
    return out.slice(0, budget);
  }, [text, untouched, s, found, mode, beside, answer, keys, content.y, content.height]);
  const later = useRef<Item>();
  const run = (it: Item) => { if (it.after) later.current = it; else it.run(); if (!it.stay) close(); };

  // Chrome's suggestions for the text, as it changes (one query a keystroke, as in Chrome's omnibox)
  useEffect(() => { request('omnibox.query', { text, mode: OPEN[mode] }); }, [text, mode]);
  useEffect(() => {
    let stale = false;
    request<{ kind: string; title: string; copy: string } | null>('answer.query', { text: text.trim() }).then(a => { if (!stale) setAnswer(a && { ...a, text }); }, () => {});
    return () => { stale = true; };
  }, [text]);

  // the keys the start page took while the bar was opening arrive with what opened it (pages/start.tsx), later than the
  // keys the host held for the field (typed after them): the new seed takes the old one's place before what follows it
  const seed = useRef(command.q ?? '');
  useEffect(() => {
    const was = seed.current, next = command.q ?? '';
    seed.current = next;
    setQ(t => t.startsWith(was) ? next + t.slice(was.length) : t);
  }, [command.q]);
  useEffect(() => { setSel(0); }, [q]);
  // the list can shrink without the text changing (a matched tab closed elsewhere): keep
  // the selection on a row that exists, or Enter dies and the highlight springs off-list
  useEffect(() => { setSel(i => Math.min(i, Math.max(0, items.length - 1))); }, [items.length]);
  // the field has the focus: the keys typed since the bar was asked for follow (the host held them)
  useEffect(() => { const i = input.current; if (i) { i.focus(); i.setSelectionRange(url ? 0 : i.value.length, i.value.length); request('overlay.focused'); } }, []);

  // @source command-select
  // the selection is one body: it rides the follow spring between rows and stretches along its travel
  const selEl = useRef<HTMLSpanElement>(null);
  const selY = useRef(spring(0)), selSt = useRef(new Stretch()), selWant = useRef(0);
  const selLoop = useMemo(() => new Loop(dt => {
    let m = step(selY.current, selWant.current, K.follow[0], 24, dt);
    m = selSt.current.update(selY.current.x, dt, 0.19) || m;
    const st = selSt.current.x;
    if (selEl.current) selEl.current.style.transform = `translateY(${selY.current.x.toFixed(2)}px) scale(${squashOf(st).toFixed(4)}, ${st.toFixed(4)})`;
    return m;
  }), []);
  useEffect(() => { selWant.current = sel * size.row; selLoop.kick(); }, [sel]);
  useEffect(() => () => selLoop.stop(), []);
  const mark = (label: string) => {
    const t = text.trim().toLowerCase(), i = t ? label.toLowerCase().indexOf(t) : -1;
    return i < 0 ? label : <>{label.slice(0, i)}<mark>{label.slice(i, i + t.length)}</mark>{label.slice(i + t.length)}</>;
  };

  // Escape is the host's (it closes the overlay)
  const key = (e: KeyboardEvent) => {
    if (e.key === 'ArrowDown') { e.preventDefault(); setSel(i => Math.min(items.length - 1, i + 1)); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); setSel(i => Math.max(0, i - 1)); }
    else if (e.key === 'Enter') { e.preventDefault(); const it = items[sel]; if (it) run(it); }
  };

  // enter from the trigger: transform-origin at the point that opened it
  const [origin, setOrigin] = useState('50% 0%');
  useEffect(() => {
    const from = command.from, r = bar.current?.getBoundingClientRect();
    if (from && r) setOrigin(`${from.x - r.left}px ${from.y - r.top}px`);
  }, []);

  const addr = addressOf(s);
  const web = current(s).tab?.url.startsWith('http');
  const accent = { ['--wb-accent' as string]: s.spaces[s.space].accent };
  const done = (e: AnimationEvent) => { if (e.target !== e.currentTarget) return; onDone(); if (leaving) later.current?.run(); };
  const out = leaving ? ' wb-cmd-out' : '';
  const head = <div class="wb-cmd-head">
    <Icon name="search" />
    <input ref={input} class="wb-cmd-in" value={q} onInput={e => setQ(e.currentTarget.value)}
      placeholder={mode === 'split' ? 'Open beside this page' : mode === 'here' && web ? `${addr.host}` : 'Search or type an address'}
      aria-label="Search or type an address" aria-controls="wb-cmd-list" aria-activedescendant={items[sel] ? `wb-cmd-${items[sel].key}` : undefined} />
  </div>;
  const list = <div class="wb-cmd-list" id="wb-cmd-list" role="listbox">
    <span class="wb-cmd-sel" ref={selEl} aria-hidden="true" style={{ opacity: items.length ? 1 : 0 }} />
    {items.map((it, i) => <button key={it.key} id={`wb-cmd-${it.key}`} role="option" aria-selected={i === sel} class="wb-cmd-row" data-squeeze="" style={{ animationDelay: `${60 + i * CMD.stagger}ms` }}
      onPointerEnter={() => setSel(i)} onClick={() => run(it)}>
      <span class="wb-cmd-icon">{it.icon}</span><span class="wb-cmd-label">{mark(it.label)}</span><span class="wb-cmd-hint">{it.hint}</span>
    </button>)}
    {!items.length && <p class="wb-cmd-empty">Nothing here by that name.</p>}
  </div>;
  // Over the start page (the store's Placement::InPage, 0.6.6's): the field is the page's search capsule, which keeps
  // its glass and hides its face, and the results hang beneath it; the page stays undimmed. Anywhere else the bar grows
  // out of what opened it at the page's top.
  const cap = s.inPage;
  return <div class="wb-cmd-layer">
    <div class={`wb-scrim${cap ? ' wb-scrim-clear' : ''}${leaving ? ' wb-scrim-out' : ''}`} onClick={close} />
    {cap
      ? <div class="wb-cmd wb-cmd-in-page" role="dialog" aria-label="Command bar" onKeyDown={key}
        style={{ ...accent, left: cap.x - content.x, top: cap.y - content.y, width: cap.w, ['--wb-capsule' as string]: `${cap.h}px` }}>
        {head}
        <div ref={bar} class={`wb-cmd-drop wb-thick wb-glass${out}`} onAnimationEnd={done}>{list}</div>
      </div>
      : <div ref={bar} class={`wb-cmd wb-thick wb-glass${out}`} role="dialog" aria-label="Command bar"
        style={{ ...accent, transformOrigin: origin }} onKeyDown={key} onAnimationEnd={done}>
        {head}
        {list}
      </div>}
  </div>;
}
