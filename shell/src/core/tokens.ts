// Ported 1:1 from the design: xuckless/the-wallpaper-project, branch pixl-playroom, commit d0dada2, src/wubble/core/tokens.ts.
/**
 * Wubble design tokens. The single source of truth: CSS custom properties are generated from this at
 * runtime (`tokenCss()`), and slint/tokens.slint mirrors it one-to-one.
 */
// @source colour
export const color = {
  // ground, dark first
  abyss: '#08090D', deep: '#11131A', shell: '#1A1D26', rim: '#2A2F3B',
  // ink
  ink: '#F2F4FA', mist: '#A3A9B8', haze: '#7E8496',
  // film: the soap-bubble sheen
  sky: '#7CC8FF', lilac: '#B8A6FF', blush: '#FF9ED8', mint: '#8AF2D0',
  coral: '#FF8F7F', amber: '#FFD98A',
  web: '#0E1016',
} as const;

/** Each Space retints the liquid, the glass and the film bias. Dye colours are deep so the ground stays dark. */
// @source spaces
export const spaces = [
  { id: 'personal', name: 'Personal', accent: color.sky, dye: ['#2F5FC4', '#7563D8', '#237E69'] },
  { id: 'work', name: 'Work', accent: color.lilac, dye: ['#6A4FD0', '#A84886', '#2F5FC4'] },
  { id: 'study', name: 'Study', accent: color.mint, dye: ['#1F8A72', '#2F5FC4', '#5E8F3A'] },
] as const;

// @source radius
export const radius = { xs: 6, sm: 10, md: 14, lg: 20, xl: 28, window: 22, pill: 999 } as const;
export const space = { 1: 4, 2: 8, 3: 12, 4: 16, 6: 24, 8: 32, 12: 48 } as const;

/** Layout of the browser chrome, in px. */
// @source layout
export const chrome = {
  inset: 8,            // gap between the window edge, the glass and the web view
  sidebarMin: 200, sidebarMax: 340, sidebarDefault: 252,
  rail: 56,            // icon-only sidebar
  row: 36, rowGap: 4,  // tab rows (44 on touch)
  rowTouch: 44,
  controls: 30,
  address: 36,
  favourite: 44,
  peekEdge: 10,        // hidden sidebar peeks when the pointer is this close to the left edge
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

/** Thick glass over live web content: the same frost (its brightness .55 keeps white text legible on a bright site). */
export const thickOverContent = glass.thick.fill;

export const font = {
  // Geist Plus in two voices: Rounded for display and for what you touch, neutral for what you read
  display: "'Geist Plus Rounded', 'Geist Plus', system-ui, sans-serif",
  ui: "'Geist Plus', system-ui, sans-serif",
} as const;

/** Type scale: [size px, weight, line-height]. */
// @source type
export const type = {
  display: [44, 700, 1], title: [24, 650, 1.2], heading: [15, 600, 1.3], body: [14, 400, 1.45], label: [12, 500, 1.3], address: [13, 450, 1],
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
  for (const [k, e] of Object.entries(motion.ease)) v.push(`--wb-ease-${k}:cubic-bezier(${e.join(',')})`);
  v.push(`--wb-font-display:${font.display}`, `--wb-font-ui:${font.ui}`);
  return v.join(';');
}
