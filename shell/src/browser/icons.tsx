// Ported from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2,
// src/wubble/browser/icons.tsx. Part of wubble, GPL-3.0-only.
//
// Changed: the glyphs are lucide's (lucide-preact, ISC, https://lucide.dev; owner, 2026-12-09: "use lucide react icons
// rather than using most of our own"), by the names the shell and wubble-core's tab menu give them; ours stay only
// where lucide has no glyph: wubble's bubble, the mark and the traffic lights' (chrome.tsx Lights). One stroke and the
// sizes are core/tokens.ts's. A favicon is the tab's own (the host's PNG data: URL), else the globe; wubble's own pages
// (model.ts PAGES: the start page, Settings) take the design's wubble:// page icons. Left out: SpaceIcon (the Spaces
// popup draws each Space with tabs.tsx SpaceGlyph).
/** Icons: lucide's by name, wubble's own marks, the Space icons, and the tabs' favicons. */
import type { JSX } from 'preact';
import {
  AppWindow, ArrowRight, ArrowRightToLine, BookOpen, Bot, Briefcase, Camera, Cast, Check, ChevronDown, ChevronLeft,
  ChevronRight, ClipboardPaste, Clock, Code, Columns2, Copy, Cpu, Download, Expand, ExternalLink, Eye, Folder, FolderOpen,
  Gauge, Globe, House, Image as Picture, Import, KeyRound, Keyboard, Languages, Layers, LayersPlus, Link, Lock, Minus, Palette,
  PanelLeft, PanelLeftDashed, Pause, Pencil, PictureInPicture2, Pin, Play, Plus, Pointer, Printer, Puzzle, QrCode, Redo2,
  Repeat, RotateCw, Save, Scissors, Search, Shield, SlidersHorizontal, Smile, Sparkle, SquareMousePointer, Star, Sun,
  TextSelect, Trash2, Undo2, User, VenetianMask, Volume2, VolumeX, WandSparkles, X, type LucideIcon,
} from 'lucide-preact';
// the address field's badges and the site menu's rows for them (./prompt.tsx)
import { CreditCard, IdCard, Landmark, Mail } from 'lucide-preact';
import { Activity, Ban, BellOff, Clipboard, CodeXml, Cookie, Database, ImageOff, KeyboardMusic, MapPin, Mic, ShieldOff, Video } from 'lucide-preact';
// the address field's site button (./site.ts SECURITY) and its Boost button
import { LockOpen, Zap } from 'lucide-preact';
import { radius, size as SIZE, stroke } from '../core/tokens';
import { pageOf, type PageId, type Tab } from './model';

/** Every glyph by the name callers give it (wubble-core tabmenu.rs names the tab menu's, //wubble/menus.cc Chrome's). */
const GLYPHS: Record<string, LucideIcon> = {
  sidebar: PanelLeft, rail: PanelLeftDashed, back: ChevronLeft, forward: ChevronRight, chevronRight: ChevronRight, chevron: ChevronDown,
  reload: RotateCw, plus: Plus, close: X, minus: Minus, search: Search, lock: Lock, code: Code, download: Download, arrow: ArrowRight,
  globe: Globe, split: Columns2, check: Check, folder: Folder, folderOpen: FolderOpen, pin: Pin, space: LayersPlus, puzzle: Puzzle,
  play: Play, pause: Pause, loop: Repeat, pip: PictureInPicture2, speaker: Volume2, muted: VolumeX, eye: Eye, expand: Expand,
  book: BookOpen, duplicate: Copy, link: Link, move: ArrowRightToLine, stack: Layers, awake: Sun, sparkle: Sparkle,
  settings: SlidersHorizontal, touch: Pointer, clock: Clock, star: Star, gauge: Gauge, agent: Bot, cpu: Cpu, open: ExternalLink,
  import: Import, palette: Palette, shield: Shield, keyboard: Keyboard, home: House, briefcase: Briefcase, edit: Pencil, trash: Trash2,
  camera: Camera,
  // Chrome's context menu rows (//wubble/menus.cc kGlyphs)
  save: Save, print: Printer, cast: Cast, inspect: SquareMousePointer, window: AppWindow, private: VenetianMask, image: Picture,
  undo: Undo2, redo: Redo2, cut: Scissors, paste: ClipboardPaste, select: TextSelect, emoji: Smile, translate: Languages, qr: QrCode,
  // password autofill (//wubble/autofill.cc kTypeGlyphs, kIconGlyphs): a login, an account, a generated password
  key: KeyRound, user: User, wand: WandSparkles,
  // address, card and entry rows (//wubble/autofill.cc kTypeGlyphs, kIconGlyphs)
  card: CreditCard, mail: Mail, id: IdCard, bank: Landmark,
  // the address field's badges and the site menu's rows for them (./prompt.tsx)
  video: Video, mic: Mic, location: MapPin, cookie: Cookie, imageOff: ImageOff, script: CodeXml, shieldOff: ShieldOff, ban: Ban,
  midi: KeyboardMusic, sensors: Activity, clipboard: Clipboard, database: Database, bellOff: BellOff,
  // the address field's site button (./site.ts SECURITY) and its Boost button
  lockOpen: LockOpen, boost: Zap,
};

/** wubble's own glyphs, lucide's 24 grid: the bubble (wubble:// pages, About). */
const OWN: Record<string, string> = {
  bubble: 'M12 3.5c4.7 0 8.5 3.8 8.5 8.5s-3.8 8.5-8.5 8.5S3.5 16.7 3.5 12 7.3 3.5 12 3.5zM8 7.6a3.6 2 -35 0 1 2.6-1.9',
};

/** Space icons by the Space's icon id: the design's three, as lucide glyphs. */
export const SPACE_ICONS: Record<string, string> = { personal: 'home', work: 'briefcase', study: 'book' };

/** An icon's size: the scale's (`xs` a badge's glyph, `sm` a small control's, the rest `md`), or px. */
const SIZES = { xs: SIZE.iconXs, sm: SIZE.iconSm, md: SIZE.icon } as const;
type IconSize = keyof typeof SIZES | number;
const px = (size: IconSize) => typeof size === 'number' ? size : SIZES[size];

export function Icon({ name, size = 'md', class: cls, style }: { name: string; size?: IconSize; class?: string; style?: JSX.CSSProperties }) {
  const Glyph = GLYPHS[name], n = px(size);
  if (Glyph) return <Glyph class={cls} style={style} size={n} strokeWidth={stroke} aria-hidden="true" />;
  return <svg class={cls} style={style} width={n} height={n} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width={stroke} stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={OWN[name] ?? name} /></svg>;
}

/** The mark, drawn as SVG for places too small for the shader (tab icon of the start page). */
export function Mark({ size = SIZE.icon }: { size?: number }) {
  return <svg width={size} height={size} viewBox="0 0 120 120" aria-hidden="true">
    <defs><linearGradient id="wb-mk-film" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#7CC8FF" /><stop offset=".36" stop-color="#B8A6FF" /><stop offset=".68" stop-color="#FF9ED8" /><stop offset="1" stop-color="#8AF2D0" /></linearGradient></defs>
    <path d="M61 9C89 8 112 30 111 59C110 90 90 112 60 111C29 110 9 92 9 61C9 31 32 10 61 9Z" fill="#1A1E2A" stroke="url(#wb-mk-film)" stroke-width="7" />
    <path d="M30 46Q37 84 46 84Q53 84 60 62Q67 84 74 84Q83 84 90 46" fill="none" stroke="url(#wb-mk-film)" stroke-width="14" stroke-linecap="round" stroke-linejoin="round" />
  </svg>;
}

/** A page's favicon from Chrome's favicon store, `size` CSS px; never fetched from a server. */
export const faviconOf = (url: string, size: number = SIZE.icon) =>
  `chrome://favicon2/?size=${size}&scaleFactor=${devicePixelRatio}x&allowGoogleServerFallback=0&pageUrl=${encodeURIComponent(url)}`;

export const PAGE_ICON: Record<PageId, string> = {
  start: 'bubble', settings: 'settings', history: 'clock', bookmarks: 'star', downloads: 'download', passwords: 'lock', archive: 'stack',
  tasks: 'gauge', agent: 'agent',
};

/** A tab's icon (or a suggestion's: anything with a favicon URL): our page's icon, the site's own favicon, or the
 *  globe. Never a letter in a square. */
export function Favicon({ tab, size = 'md' }: { tab: Pick<Tab, 'favicon'> & { url?: string } | undefined; size?: IconSize }) {
  const page = tab?.url ? pageOf(tab.url) : undefined, n = px(size);
  if (page) return page === 'start' ? <Mark size={n} /> : <Icon name={PAGE_ICON[page]} size={n} />;
  if (!tab?.favicon) return <Icon name="globe" size={n} />;
  // A tab's own favicon is the host's 1x picture (a data: URL): the favicon store is asked for the size shown instead
  // (at the screen's scale), the host's picture kept for a page the store has none of. An icon smaller than the tile
  // (a site with only 16 px) is drawn at its own size, centred (padding), never stretched.
  const own = tab.favicon.startsWith('data:') && tab.url;
  return <img src={own ? faviconOf(tab.url!, n) : tab.favicon} width={n} height={n} alt="" draggable={false}
    style={{ borderRadius: radius.xs, display: 'block', boxSizing: 'border-box' }}
    onLoad={e => { const i = e.currentTarget, native = Math.round(i.naturalWidth / devicePixelRatio); i.style.padding = native > 0 && native < n ? `${(n - native) / 2}px` : ''; }}
    onError={e => { if (own && e.currentTarget.src !== tab.favicon) e.currentTarget.src = tab.favicon; }} />;
}
