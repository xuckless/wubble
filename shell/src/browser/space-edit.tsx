// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Editing a Space: its name, icon, colour and deletion. Ported from wubble 0.6.6 (tag v0.6.6, ui/components/settings.slint
// Spaces group: the icon tile that takes the next icon on a click, the name field that renames on Enter, the Swatches
// of SpaceColours.all in the design's order (the store gives the colour its dyes, wubble-core dye.rs), and "Press − again to delete X and close its tabs"). The one editor of
// Settings > Spaces and of the Spaces popup's row menu: each hands it its own `ops`, which send the store's actions
// (RenameSpace, SetSpaceIcon, EditSpaceTheme, DeleteSpace); nothing is kept here but the field's text, the delete
// button's first press and whether the colour field is shown.
//
// The tint's strength, the colour field, its harmonies and the grain are Phi Browser's Space theme editor
// (phibrowser-mac Sources/UserInterface/Preferences/SpaceThemeEditorView.swift, Apache-2.0, Copyright 2026 Phinomenon
// Inc.), drawn in wubble's look: the field is a hue wheel (the angle; from the right, clockwise) darkening to its centre
// (the radius: the lightness), its handles the store's (wubble-core theme.rs Theme::shaded); every drag is an edit the
// store's palette maths applies (palette.rs).
import { useState } from 'preact/hooks';
import SPACES from '../../../crates/wubble-core/src/spaces.json';
import { HARMONIES, type Theme } from './model';
import { Icon, SPACE_ICONS } from './icons';
import { SpaceGlyph } from './tabs';
import './space-edit.css';
import { tipOf } from './notices';

/** What the editor needs of a Space (the store's row as the shell or Settings holds it). */
export interface Editable { id: number; name: string; icon: string; accent: string; theme: Theme; agent?: boolean }
/** An edit of a Space's look, as wubble-core theme.rs Edit reads it. */
export type ThemeEdit = { Colour: string } | { Handle: { index: number; x: number; y: number; snap: boolean } }
  | { Harmony: typeof HARMONIES[number] } | { Intensity: number } | { Grain: number };
/** `remove`: the editor's own delete button (the Spaces popup's); Settings deletes from its list editor instead. */
export interface SpaceOps { rename(name: string): void; icon(icon: string): void; edit(edit: ThemeEdit): void; remove?(): void }

/** The harmonies' names: one colour, two near ones, two opposite, three near (palette.rs Harmony). */
const HARMONY_NAMES: Record<typeof HARMONIES[number], string> = { Single: 'One', Analogous: 'Near', Complementary: 'Opposite', Three: 'Three' };
/** A handle's step on an arrow key, of the field. */
const NUDGE = 0.02;

/** The Space colours: the design's in its order (0.6.6 SpaceColours.all), then the presets (spaces.json, the store's
 *  table: wubble-core theme.rs). */
export const SPACE_COLOURS = SPACES.colours.map(c => [c.name, c.accent] as const);

/** The icon after `icon` in the design's order; one that is none of them (an emoji, Arc's) starts the order. */
export const nextIcon = (icon: string) => {
  const ids = Object.keys(SPACE_ICONS);
  return ids[(ids.indexOf(icon) + 1) % ids.length];
};

/** The colour field: the handles on the hue wheel, dragged (the nearest to the pointer) or moved with the arrow keys. */
function Field({ theme, edit }: { theme: Theme; edit: SpaceOps['edit'] }) {
  const [held, setHeld] = useState(-1);
  const to = (index: number, x: number, y: number, snap: boolean) => edit({ Handle: { index, x, y, snap } });
  const at = (e: PointerEvent) => {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return [(e.clientX - r.left) / r.width, (e.clientY - r.top) / r.height] as const;
  };
  return <div class="wb-sp-field" role="group" aria-label="Colours"
    onPointerDown={e => {
      const [x, y] = at(e);
      const near = theme.handles.reduce((best, h, i) => Math.hypot(h.x - x, h.y - y) < Math.hypot(theme.handles[best].x - x, theme.handles[best].y - y) ? i : best, 0);
      e.currentTarget.setPointerCapture(e.pointerId);
      setHeld(near);
      to(near, x, y, true);
    }}
    onPointerMove={e => { if (held >= 0) to(held, ...at(e), true); }}
    onPointerUp={() => setHeld(-1)} onPointerCancel={() => setHeld(-1)}>
    {theme.handles.map((h, i) => <button key={i} class={`wb-sp-handle${i === 0 ? ' first' : ''}`} tabIndex={0}
      aria-label={`Colour ${i + 1}: ${h.colour}`} style={{ left: `${h.x * 100}%`, top: `${h.y * 100}%`, background: h.colour }}
      onKeyDown={e => {
        const d = { ArrowLeft: [-NUDGE, 0], ArrowRight: [NUDGE, 0], ArrowUp: [0, -NUDGE], ArrowDown: [0, NUDGE] }[e.key];
        if (!d) return;
        e.preventDefault(); e.stopPropagation();
        to(i, h.x + d[0], h.y + d[1], false);
      }} />)}
  </div>;
}

/** A 0..1 setting of the look as a slider, in per cent. */
function Amount({ name, value, set }: { name: string; value: number; set(v: number): void }) {
  return <label class="wb-sp-amount"><span>{name}</span>
    <input type="range" min={0} max={100} value={Math.round(value * 100)}
      onInput={e => set(Number(e.currentTarget.value) / 100)} onKeyDown={e => e.stopPropagation()} />
    <output>{Math.round(value * 100)}%</output></label>;
}

export function SpaceEdit({ sp, ops, last = false }: { sp: Editable; ops: SpaceOps; /** the only Space: it stays */ last?: boolean }) {
  // the delete button's first press; any other focus or leaving the editor takes it back
  const [asked, setAsked] = useState(false);
  const [custom, setCustom] = useState(false);
  const { theme } = sp, harmony = theme.palette?.harmony ?? 'Single';
  const commit = (el: HTMLInputElement) => {
    const name = el.value.trim();
    if (name && name !== sp.name) ops.rename(name); else el.value = sp.name;
  };
  return <div class="wb-sp-edit" onFocusOut={e => { if (!(e.relatedTarget as HTMLElement | null)?.closest?.('.wb-sp-del')) setAsked(false); }}>
    <div class="wb-sp-line">
      <button class="wb-sp-icon wb-press" aria-label={`${sp.name} icon: next`} {...tipOf('Next icon')} onClick={() => ops.icon(nextIcon(sp.icon))}>
        <SpaceGlyph icon={sp.icon} />
      </button>
      <input key={`${sp.id}:${sp.name}`} class="wb-sp-name" type="text" defaultValue={sp.name} aria-label="Space name" spellcheck={false}
        onBlur={e => commit(e.currentTarget)}
        onKeyDown={e => {
          e.stopPropagation();
          if (e.key === 'Enter') e.currentTarget.blur();
          else if (e.key === 'Escape') { e.preventDefault(); e.currentTarget.value = sp.name; e.currentTarget.blur(); }
        }} />
    </div>
    <div class="wb-sp-swatches" role="radiogroup" aria-label={`${sp.name} colour`}>
      {SPACE_COLOURS.map(([name, hex]) => <button key={name} class="wb-sp-sw wb-press" role="radio" aria-label={name} {...tipOf(name)}
        aria-checked={!theme.palette && hex === sp.accent} style={{ background: hex }}
        onClick={() => { if (theme.palette || hex !== sp.accent) ops.edit({ Colour: hex }); }} />)}
    </div>
    <Amount name="Tint" value={theme.intensity} set={v => ops.edit({ Intensity: v })} />
    <button class="wb-sp-more wb-press" aria-expanded={custom} onClick={() => setCustom(!custom)}>
      <Icon name="palette" /><span>Custom colours</span><Icon name="chevron" class={custom ? 'open' : undefined} />
    </button>
    {custom && <div class="wb-sp-custom">
      <Field theme={theme} edit={ops.edit} />
      <div class="wb-sp-harmony" role="radiogroup" aria-label="Harmony">
        {HARMONIES.map(h => <button key={h} class="wb-press" role="radio" aria-checked={h === harmony}
          onClick={() => { if (h !== harmony) ops.edit({ Harmony: h }); }}>{HARMONY_NAMES[h]}</button>)}
      </div>
      <Amount name="Grain" value={theme.grain} set={v => ops.edit({ Grain: v })} />
    </div>}
    {ops.remove && <button class={`wb-sp-del wb-press${asked ? ' asked' : ''}`} disabled={last} {...tipOf(last ? 'The last Space stays' : undefined)}
      onClick={() => (asked ? ops.remove!() : setAsked(true))}>
      <Icon name="trash" />
      <span>{asked ? `Press again to delete ${sp.name} and close its tabs` : 'Delete Space'}</span>
    </button>}
  </div>;
}
