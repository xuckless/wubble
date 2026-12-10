// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/icons.tsx. Part of wubble, GPL-3.0-only.
//
// Changed: SPACE_ICONS are the paths the design resolves at build time (its fallbacks overridden by
// src/wubble/slint/space-icons.json), written out; a favicon is the tab's own (the host's PNG data: URL), else the
// globe; wubble's own pages (model.ts PAGES: the start page, Settings) take the design's wubble:// page icons. Left out:
// SpaceIcon (the Spaces popup draws each Space with tabs.tsx SpaceGlyph).
/** Icons: one stroke family (24 grid, 1.7 stroke, round caps), the Space icons, and the tabs' favicons. */
import type { JSX } from 'preact';
import { pageOf, type PageId, type Tab } from './model';

const P: Record<string, string> = {
  sidebar: 'M4 5h16v14H4zM9.5 5v14',
  back: 'M15 5l-7 7 7 7',
  forward: 'M9 5l7 7-7 7',
  reload: 'M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4.5v4.5H15',
  plus: 'M12 5v14M5 12h14',
  close: 'M6.5 6.5l11 11M17.5 6.5l-11 11',
  search: 'M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM20 20l-4-4',
  lock: 'M6.5 11h11v9h-11zM9 11V8a3 3 0 0 1 6 0v3',
  code: 'M8.5 7 3.5 12l5 5M15.5 7l5 5-5 5M13.5 4.5l-3 15',
  download: 'M12 4v11m-5-5 5 5 5-5M5 20h14',
  arrow: 'M5 12h14m-6-6 6 6-6 6',
  globe: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18',
  split: 'M4 5h16v14H4zM12 5v14',
  rail: 'M4 5h16v14H4zM8 5v14M5.6 9h.8M5.6 12h.8M5.6 15h.8',
  share: 'M12 15V4m-5 5 5-5 5 5M5 13v7h14v-7',
  // the touch kit's (pages/touch-kit.tsx PATH): the menu's chevron and the chosen row's check
  chevron: 'm6 9 6 6 6-6',
  check: 'm5 12 4 4L19 6',
  // wubble: the sidebar's folders and pins, in the family's stroke
  folder: 'M3.5 7.5A1.5 1.5 0 0 1 5 6h4l2 2h8a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5z',
  folderOpen: 'M3.5 17.5V7.5A1.5 1.5 0 0 1 5 6h4l2 2h7a1.5 1.5 0 0 1 1.5 1.5V11M3.5 17.5 6 11.8A1.5 1.5 0 0 1 7.4 11H20a1 1 0 0 1 .9 1.4l-2.4 5.7a1.5 1.5 0 0 1-1.4.9H5a1.5 1.5 0 0 1-1.5-1.5z',
  pin: 'M9 4h6M10 4v5l-3 4h10l-3-4V4M12 13v7',
  space: 'M4 6h16M4 12h16M4 18h10M18 15v6M15 18h6',
  // wubble: the extensions menu (the strip's last button), in the family's stroke
  puzzle: 'M5 9.5V6.5A1.5 1.5 0 0 1 6.5 5h3a2 2 0 1 1 4 0h3A1.5 1.5 0 0 1 18 6.5v3a2 2 0 1 1 0 4v4a1.5 1.5 0 0 1-1.5 1.5h-4a2 2 0 1 0-4 0h-2A1.5 1.5 0 0 1 5 17.5v-4a2 2 0 1 0 0-4z',
  // wubble: the video controls and the picture-in-picture card, wubble 0.6.6's glyphs (tag v0.6.6,
  // crates/wubble-ui/ui/kit/gen/icons.slint play, chevron-right, touch-l128..131; ui/kit/derived.slint pause, loop, pip)
  play: 'M8 5.5v13l10-6.5z',
  pause: 'M8.5 5.5v13M15.5 5.5v13',
  loop: 'M16.5 4.5l3 3-3 3M19.5 7.5H8a4 4 0 0 0-4 4M7.5 19.5l-3-3 3-3M4.5 16.5H16a4 4 0 0 0 4-4',
  pip: 'M3.5 5.5h17v13h-17zM12 11.5h6.5v5H12z',
  speaker: 'M3 10h4l5-4v12l-5-4H3zM15.5 9.5q2 2.5 0 5M18 7q4.5 5 0 10',
  muted: 'M3 10h4l5-4v12l-5-4H3zM16 10l4 4m0-4-4 4',
  // wubble: the screenshot picker's visible page and full page (0.6.6 kit/derived.slint eye, controls/icon.slint expand)
  eye: 'M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12zM12 14.8a2.8 2.8 0 1 0 0-5.6 2.8 2.8 0 0 0 0 5.6z',
  expand: 'M8 16 16 8M10 8h6v6',
  // wubble: reader mode, the address pill's book (0.6.6 kit/chrome/address-pill.slint Glyph.book, the design's
  // pages/touch-kit.tsx)
  book: 'M5 4h6a2 2 0 0 1 2 2v14a2 2 0 0 0-2-2H5zM19 4h-4a2 2 0 0 0-2 2v14a2 2 0 0 1 2-2h4z',
  chevronRight: 'm9 6 6 6-6 6',
  // the tab menu's (wubble-core tabmenu.rs icon names): the touch kit's PATH (duplicate, link, move); the design's
  // settings `spaces` glyph as `stack` and wubble 0.6.6's `awake` and the kit's `sparkle` (the agent mark), as 0.6.6 had them
  duplicate: 'M9 8h11v13H9zM4 16V3h11',
  link: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1',
  move: 'M4 12h12m-4-4 4 4-4 4M20 5v14',
  stack: 'M7 4.5h10M5.5 8h13M4 11.5h16v8H4z',
  awake: 'M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7zM12 3v2M12 19v2M3 12h2M19 12h2M5.6 5.6l1.4 1.4M17 17l1.4 1.4M5.6 18.4 7 17M17 7l1.4-1.4',
  sparkle: 'M12 4v4M12 16v4M4 12h4M16 12h4',
  // wubble:// pages
  settings: 'M4 7h7M17 7h3M14 4.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5zM4 17h3M13 17h7M10 14.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5z',
  bubble: 'M12 3.5c4.7 0 8.5 3.8 8.5 8.5s-3.8 8.5-8.5 8.5S3.5 16.7 3.5 12 7.3 3.5 12 3.5zM8 7.6a3.6 2 -35 0 1 2.6-1.9',
  touch: 'M9 11V5.5a1.5 1.5 0 0 1 3 0V10l5.2 1a2 2 0 0 1 1.6 2.3l-.9 5A2.5 2.5 0 0 1 15.4 20.5H11a3 3 0 0 1-2.4-1.2L5.2 15a1.5 1.5 0 0 1 2.3-1.9L9 14.5',
  room: 'M4 5h16v14H4zM14 5v14M16.5 9.5h1.5M16.5 12.5h1.5',
  foundations: 'M12 3.5l8.5 4.5-8.5 4.5L3.5 8zM3.5 12l8.5 4.5 8.5-4.5M3.5 16l8.5 4.5 8.5-4.5',
  // wubble: 0.6.6's list pages' icons (tag v0.6.6, ui/kit/derived.slint clock, star, gauge; the archive's `stack` is above; the agent the settings Agents section's)
  clock: 'M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17zM12 7.5V12l3 2',
  star: 'M12 3.8l2.5 5.2 5.7.8-4.1 4 1 5.7L12 16.8 6.9 19.5l1-5.7-4.1-4 5.7-.8z',
  gauge: 'M4.5 17a7.5 7.5 0 1 1 15 0M12 17l3.5-4.5',
  agent: 'M6.5 8.5h11v9h-11zM12 8.5V5.5M12 5.5h.01M9.5 12.5h.01M14.5 12.5h.01M4 12v2M20 12v2',
};

/** Space icons. The Slint port exports the same paths so the app and the reference never drift. */
export const SPACE_ICONS: Record<string, string> = {
  personal: 'M4 10.5 12 4l8 6.5M6 9v9.5A1.5 1.5 0 0 0 7.5 20h9a1.5 1.5 0 0 0 1.5-1.5V9M10 20v-4a2 2 0 0 1 4 0v4',
  work: 'M5 7.5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2ZM9 7.5V6a1.5 1.5 0 0 1 1.5-1.5h3A1.5 1.5 0 0 1 15 6v1.5M3 12.5h18M12 11v3',
  study: 'M12 7C10.2 5.4 7.4 4.7 4 5v12.5c3.4-.3 6.2.4 8 2M12 7c1.8-1.6 4.6-2.3 8-2v12.5c-3.4-.3-6.2.4-8 2M12 7v12.5',
};

/** The path of icon `name` (a path itself when it is none), for a drawing that sizes the strokes' box itself. */
export const iconPath = (name: string) => P[name] ?? name;

export function Icon({ name, size = 16, stroke = 1.7, class: cls, style }: { name: keyof typeof P | string; size?: number; stroke?: number; class?: string; style?: JSX.CSSProperties }) {
  return <svg class={cls} style={style} width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width={stroke} stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={P[name] ?? name} /></svg>;
}

/** The mark, drawn as SVG for places too small for the shader (tab icon of the start page). */
export function Mark({ size = 18 }: { size?: number }) {
  return <svg width={size} height={size} viewBox="0 0 120 120" aria-hidden="true">
    <defs><linearGradient id="wb-mk-film" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#7CC8FF" /><stop offset=".36" stop-color="#B8A6FF" /><stop offset=".68" stop-color="#FF9ED8" /><stop offset="1" stop-color="#8AF2D0" /></linearGradient></defs>
    <path d="M61 9C89 8 112 30 111 59C110 90 90 112 60 111C29 110 9 92 9 61C9 31 32 10 61 9Z" fill="#1A1E2A" stroke="url(#wb-mk-film)" stroke-width="7" />
    <path d="M30 46Q37 84 46 84Q53 84 60 62Q67 84 74 84Q83 84 90 46" fill="none" stroke="url(#wb-mk-film)" stroke-width="14" stroke-linecap="round" stroke-linejoin="round" />
  </svg>;
}

/** A page's favicon from Chrome's favicon store, `size` CSS px; never fetched from a server. */
export const faviconOf = (url: string, size = 16) =>
  `chrome://favicon2/?size=${size}&scaleFactor=${devicePixelRatio}x&allowGoogleServerFallback=0&pageUrl=${encodeURIComponent(url)}`;

export const PAGE_ICON: Record<PageId, string> = {
  start: 'bubble', settings: 'settings', history: 'clock', bookmarks: 'star', downloads: 'download', passwords: 'lock', archive: 'stack',
  tasks: 'gauge', agent: 'agent',
};

/** A tab's icon (or a suggestion's: anything with a favicon URL): our page's icon, the site's own favicon, or the
 *  globe. Never a letter in a square. */
export function Favicon({ tab, size = 16 }: { tab: Pick<Tab, 'favicon'> & { url?: string } | undefined; size?: number }) {
  const page = tab?.url ? pageOf(tab.url) : undefined;
  if (page) return page === 'start' ? <Mark size={size + 2} /> : <Icon name={PAGE_ICON[page]} size={size} />;
  if (!tab?.favicon) return <Icon name="globe" size={size} />;
  return <img src={tab.favicon} width={size} height={size} alt="" style={{ borderRadius: 3, display: 'block' }} />;
}
