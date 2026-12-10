// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Reader mode's typography strip: ported from wubble 0.6.6 (tag v0.6.6,
// crates/wubble-ui/ui/components/reader-controls.slint). Text size (minus, value, plus), column, font and theme as
// segmented choices, and a way out. The design has no reader: the strip is the touch dock in the kit's controls.
// Each choice reports the setting it changes (`reader.*`) with its new value, the word reader.rs's serde writes
// (size: the number as text); the store refuses a size outside reader.rs's SIZE_RANGE, so the bounds live only
// there. Whether it shows is the store's: it is mounted while the store has it, never by a prop here.
import { Segmented } from '../pages/touch-kit';
import { Icon } from './icons';
import { tipOf } from './notices';

/** reader.rs ReaderPrefs, its words as the store keeps them. */
export interface ReaderPrefsView { size: number; width: string; font: string; theme: string }

/** The words of reader.rs `Choice::WORDS`, with the labels shown. */
const CHOICES = [
  { key: 'width', label: 'Column', items: [['narrow', 'Narrow'], ['medium', 'Medium'], ['wide', 'Wide']] },
  { key: 'font', label: 'Font', items: [['serif', 'Serif'], ['sans', 'Sans']] },
  { key: 'theme', label: 'Theme', items: [['dark', 'Dark'], ['light', 'Light'], ['sepia', 'Sepia']] },
] as const;

export function ReaderControls({ prefs, onSetting, onClose }: {
  prefs: ReaderPrefsView; onSetting(key: string, value: string): void; onClose(): void;
}) {
  const size = (by: number) => onSetting('reader.size', String(prefs.size + by));
  return <div class="wb-rdock" role="toolbar" aria-label="Reader">
    <button class="wb-ib wb-press" aria-label="Smaller text" {...tipOf('Smaller text')} onClick={() => size(-1)}><Icon name="minus" /></button>
    <span class="wb-num" aria-live="polite">{prefs.size}</span>
    <button class="wb-ib wb-press" aria-label="Larger text" {...tipOf('Larger text')} onClick={() => size(1)}><Icon name="plus" /></button>
    {CHOICES.map(c => <Segmented key={c.key} class="st-seg" label={c.label} value={prefs[c.key]}
      items={c.items.map(([id, label]) => ({ id, label }))} onChange={id => onSetting(`reader.${c.key}`, id)} />)}
    <button class="wb-ib wb-press" aria-label="Close reader" {...tipOf('Close reader')} onClick={onClose}><Icon name="close" /></button>
  </div>;
}
