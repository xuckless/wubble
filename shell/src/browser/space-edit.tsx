// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Editing a Space: its name, icon, colour and deletion. Ported from wubble 0.6.6 (tag v0.6.6, ui/components/settings.slint
// Spaces group: the icon tile that takes the next icon on a click, the name field that renames on Enter, the Swatches
// of SpaceColours.all in the design's order, and "Press − again to delete X and close its tabs"). The one editor of
// Settings > Spaces and of the Spaces popup's row menu: each hands it its own `ops`, which send the store's actions
// (RenameSpace, SetSpaceIcon, SetSpaceTheme, DeleteSpace); nothing is kept here but the field's text and the delete
// button's first press.
import { useState } from 'preact/hooks';
import { color, spaces as DESIGN } from '../core/tokens';
import { Icon, SPACE_ICONS } from './icons';
import { SpaceGlyph } from './tabs';
import './space-edit.css';

/** What the editor needs of a Space (the store's row as the shell or Settings holds it). */
export interface Editable { id: number; name: string; icon: string; accent: string; agent?: boolean }
export interface SpaceOps { rename(name: string): void; icon(icon: string): void; tint(accent: string, dye: string[]): void; remove(): void }

/** The Space colours, the design's order (0.6.6 SpaceColours.all). */
export const SPACE_COLOURS = [['Sky', color.sky], ['Lilac', color.lilac], ['Blush', color.blush], ['Mint', color.mint], ['Amber', color.amber], ['Coral', color.coral]] as const;

/** `hex` blended over `over` by `k` (0 = over, 1 = hex), `#rrggbb`. */
const blend = (hex: string, over: string, k: number) => {
  const c = (h: string, i: number) => parseInt(h.slice(1 + 2 * i, 3 + 2 * i), 16);
  return `#${[0, 1, 2].map(i => Math.round(c(hex, i) * k + c(over, i) * (1 - k)).toString(16).padStart(2, '0')).join('')}`;
};
/** A colour's three backdrop dyes: the design's own for the Space it gave that accent, else the accent sunk into the
 *  ground in the same three depths (the design says the dyes are deep so the ground stays dark). */
export const dyesOf = (accent: string): string[] =>
  [...(DESIGN.find(s => s.accent === accent)?.dye ?? [0.5, 0.4, 0.3].map(k => blend(accent, color.abyss, k)))];

/** The icon after `icon` in the design's order; one that is none of them (an emoji, Arc's) starts the order. */
export const nextIcon = (icon: string) => {
  const ids = Object.keys(SPACE_ICONS);
  return ids[(ids.indexOf(icon) + 1) % ids.length];
};

export function SpaceEdit({ sp, ops, last }: { sp: Editable; ops: SpaceOps; /** the only Space: it stays */ last: boolean }) {
  // the delete button's first press; any other focus or leaving the editor takes it back
  const [asked, setAsked] = useState(false);
  const commit = (el: HTMLInputElement) => {
    const name = el.value.trim();
    if (name && name !== sp.name) ops.rename(name); else el.value = sp.name;
  };
  return <div class="wb-sp-edit" onFocusOut={e => { if (!(e.relatedTarget as HTMLElement | null)?.closest?.('.wb-sp-del')) setAsked(false); }}>
    <div class="wb-sp-line">
      <button class="wb-sp-icon wb-press" aria-label={`${sp.name} icon: next`} title="Next icon" onClick={() => ops.icon(nextIcon(sp.icon))}>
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
      {SPACE_COLOURS.map(([name, hex]) => <button key={name} class="wb-sp-sw wb-press" role="radio" aria-label={name} title={name}
        aria-checked={hex === sp.accent} style={{ background: hex }} onClick={() => { if (hex !== sp.accent) ops.tint(hex, dyesOf(hex)); }} />)}
    </div>
    <button class={`wb-sp-del wb-press${asked ? ' asked' : ''}`} disabled={last} title={last ? 'The last Space stays' : undefined}
      onClick={() => (asked ? ops.remove() : setAsked(true))}>
      <Icon name="trash" />
      <span>{asked ? `Press again to delete ${sp.name} and close its tabs` : 'Delete Space'}</span>
    </button>
  </div>;
}
