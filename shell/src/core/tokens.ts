// Ported 1:1 from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2, src/wubble/core/tokens.ts.
/**
 * Wubble design tokens. The single source of truth: CSS custom properties are generated from this at
 * runtime (`tokenCss()`); the host's native skin (engine/src/wubble/skin.h) mirrors its sizes.
 */
import SPACES from '../../../crates/wubble-core/src/spaces.json';

/** A Space colour's accent from the one table of Space colours (crates/wubble-core/src/spaces.json: the design's film
 *  colours and the presets, which the store reads too). */
const film = (id: string) => SPACES.colours.find(c => c.id === id)!.accent;

// @source colour
export const color = {
  // ground, dark first
  abyss: '#08090D', deep: '#11131A', shell: '#1A1D26', rim: '#2A2F3B',
  // ink
  ink: '#F2F4FA', mist: '#A3A9B8', haze: '#7E8496',
  // film: the soap-bubble sheen
  sky: film('sky'), lilac: film('lilac'), blush: film('blush'), mint: film('mint'),
  coral: film('coral'), amber: film('amber'),
  web: '#0E1016',
} as const;

/** Each Space retints the liquid, the glass and the film bias. Dye colours are deep so the ground stays dark. */
// @source spaces
// Changed (wubble): the design's three, from the table the store makes them from (spaces.json `spaces`).
export const spaces = SPACES.spaces.map(sp => {
  const c = SPACES.colours.find(c => c.id === sp.colour)!;
  return { id: sp.icon, name: sp.name, accent: c.accent, dye: c.dye! };
});

/** φ, the golden ratio. Every length in the shell is on one scale built from it (docs/decisions.md, "The φ scale"):
 *  13 px, the body text, times a power of φ. */
export const PHI = (1 + Math.sqrt(5)) / 2;
/** A length: 13·φ^(n/2), rounded down so it never grows past what it replaces. n = -2…13 gives
 *  8 10 13 16 21 26 34 43 55 70 89 113 144 183 233 296: the even steps are Fibonacci numbers, the odd ones sit √φ
 *  between them. */
const phi = (n: number) => Math.floor(13 * PHI ** (n / 2));
/** A type size: 13·φ^(k/4), to the half px. */
const phiType = (k: number) => Math.round(13 * PHI ** (k / 4) * 2) / 2;

// @source radius
/** Radii, Fibonacci steps; nested tiles are concentric (outer − the inset between them). */
export const radius = { xs: 3, sm: 5, md: 8, lg: 13, xl: 21, window: 21, pill: 999 } as const;
/** Spacing, the Fibonacci steps. */
export const space = { 1: 2, 2: 3, 3: 5, 4: 8, 5: 13, 6: 21, 7: 34 } as const;

/** Sizes of things, px: icons, controls and rows, the popover frame, the wide panels. */
export const size = {
  iconXs: phi(-2),      // 8: a badge's glyph
  iconSm: phi(0),       // 13: a glyph inside a row's small control, the address's lock
  icon: phi(1),         // 16: every other icon
  controlSm: phi(2),    // 21: a row's close and sound buttons, keys, the status bubble
  control: phi(3),      // 26: icon buttons, menu rows, small buttons, the tooltip
  row: phi(4),          // 34: sidebar rows, the address, essentials, command rows, fields, buttons
  rowTall: phi(5),      // 43: touch rows, the command bar's field, the toast, two-line rows
  panelTop: phi(7),     // 70: the command bar's and a sheet's distance below the page's top
  panel: phi(13),       // 296: a side panel's width (the Boost editor)
  sheet: phi(14),       // 377: a sheet's width
  command: phi(15),     // 479: the command bar's width
  field: phi(10),       // 144: the Space colour editor's field
} as const;
/** Icon strokes: one width for every icon (lucide's 24 grid). */
export const stroke = 1.75;

/** The one popover frame (browser/popover.tsx, touch.css .tp-menu): its width, padding, row and the cap on its height
 *  (width × φ). */
export const popover = {
  width: phi(12),                       // 233
  pad: space[3],                        // 5
  row: size.control,                    // 26
  gap: space[4],                        // 8 between its button and it
  maxHeight: Math.round(phi(12) * PHI), // 377
} as const;

/** Layout of the browser chrome, in px. */
// @source layout
export const chrome = {
  inset: space[4],     // 8: gap between the window edge, the glass and the web view
  sidebarMin: phi(10), sidebarMax: phi(13), sidebarDefault: phi(11), // 144, 296, 183 (wubble-core state.rs SIDEBAR_*)
  rail: phi(6),        // 55: icon-only sidebar
  // macOS: the system's own traffic lights stand in the lights' box (//wubble frame_mac.mm, centred in it): Chrome's
  // caption-button bounds on macOS 26, the larger of its two (browser_frame_view_mac.mm GetCaptionButtonBounds, 60 x
  // 14; 52 x 12 before 26). Their rail is wider, to hold them with 5 a side: 70 (φ⁷).
  lightsNative: 60, railNative: 60 + 2 * space[3],
  railTile: size.rowTall,   // 43: the rail's tiles (tab rows, address, new tab, essentials, bottom bar, PiP card)
  railIcon: size.controlSm, // 21: their glyphs and favicons
  row: size.row, rowGap: space[2],  // tab rows 34, 3 apart
  rowTouch: size.rowTall,           // 43 on touch
  peekEdge: space[4],  // hidden sidebar peeks when the pointer is this close to the left edge
  windowMin: { w: 560, h: 380 },
} as const;

/**
 * Glass tiers, coloured frost: backdrop blur, saturation, brightness, a translucent milk fill, shadow (y / blur).
 * The WebGL glass does the same thing its own way (scene.ts › glass-frost): the deepest blur levels, the light
 * pulled toward a milky floor, the colour lifted.
 */
// @source glass-tiers
export const glass = {
  thin: { blur: 24, saturate: 1.7, brightness: 1.08, fill: 'rgba(255,255,255,.09)', shadow: [8, 22] },
  regular: { blur: 36, saturate: 1.7, brightness: 1, fill: 'rgba(190,198,216,.11)', shadow: [14, 36] },
  thick: { blur: 48, saturate: 1.7, brightness: 0.55, fill: 'rgba(70,74,86,.42)', shadow: [20, 50] },
} as const;

/** Thick glass over live web content the host blurs (TOP over the page): the native blur has no brightness, so the
 *  frost's .55, which keeps white text legible on a bright site, is folded into the fill. Over a page p the frost is
 *  (1 − a)·b·p + a·c; one layer of alpha 1 − (1 − a)·b and colour a·c / that alpha draws the same. */
export const thickOverContent = (() => {
  const [r, g, b, a] = glass.thick.fill.match(/[\d.]+/g)!.map(Number), keep = (1 - a) * glass.thick.brightness;
  return `rgba(${[r, g, b].map(c => Math.round(a * c / (1 - keep))).join(',')},${+(1 - keep).toFixed(3)})`;
})();

export const font = {
  // Geist Plus in two voices: Rounded for display and for what you touch, neutral for what you read
  display: "'Geist Plus Rounded', 'Geist Plus', system-ui, sans-serif",
  ui: "'Geist Plus', system-ui, sans-serif",
} as const;

/** Type scale: [size px, weight, line-height]. */
// @source type
/** Type scale: [size px, weight, line-height], 13·φ^(k/4) around the 13 px body. */
export const type = {
  display: [phiType(8), 700, 1], title: [phiType(4), 650, 1.2], lead: [phiType(2), 500, 1.3], heading: [phiType(1), 600, 1.3],
  body: [phiType(0), 400, 1.45], label: [phiType(-1), 500, 1.3], tiny: [phiType(-2), 600, 1.2],
} as const;

// @source motion
export const motion = {
  ease: { out: [0.22, 1, 0.36, 1], inOut: [0.65, 0, 0.35, 1], spring: [0.3, 1.55, 0.5, 1] },
  overlap: { in: 240, out: 190, blur: 4, shift: 7, stagger: 30 },

  dropdown: { in: 220, out: 176, from: 0.95 },
} as const;

/** CSS custom properties for every token. */
export function tokenCss() {
  const v: string[] = [];
  for (const [k, c] of Object.entries(color)) v.push(`--wb-${k}:${c}`);
  for (const [k, r] of Object.entries(radius)) v.push(`--wb-r-${k}:${r}px`);
  for (const [k, s] of Object.entries(space)) v.push(`--wb-s-${k}:${s}px`);
  for (const [k, s] of Object.entries(size)) v.push(`--wb-${k}:${s}px`);
  for (const [k, s] of Object.entries(popover)) v.push(`--wb-pop-${k}:${s}px`);
  for (const [k, [px]] of Object.entries(type)) v.push(`--wb-t-${k}:${px}px`);
  v.push(`--wb-thick-over-content:${thickOverContent}`);
  v.push(`--wb-inset:${chrome.inset}px`, `--wb-rail:${chrome.rail}px`, `--wb-lights-native:${chrome.lightsNative}px`, `--wb-rail-tile:${chrome.railTile}px`, `--wb-rail-icon:${chrome.railIcon}px`, `--wb-sidebar:${chrome.sidebarDefault}px`, `--wb-stroke:${stroke}`);
  for (const [k, e] of Object.entries(motion.ease)) v.push(`--wb-ease-${k}:cubic-bezier(${e.join(',')})`);
  v.push(`--wb-font-display:${font.display}`, `--wb-font-ui:${font.ui}`);
  return v.join(';');
}
