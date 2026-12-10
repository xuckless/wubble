// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The Boost editor, docked at the page's right edge: ported from wubble 0.6.6
// (crates/wubble-ui/ui/components/boost-panel.slint). The design has no editor, so, as in 0.6.6, it is built from the
// design's parts: settings rows (On, Script runs, Tint) and fields, code areas, the tint swatches and a strength slider.
// Props in, intents out: the draft is the store's (wubble-core boost.rs `Boost`, the host's editor), every keystroke is
// an intent the host echoes back, and whether the panel shows is the store's (`shown`). CSS applies to the page as it is
// typed; a script on Done (the page reloads). Left out: 0.6.6's hold-to-delete button (a plain button here: the host or
// store asks again) and its text-reload serial (the fields are controlled).
import { color } from '../core/tokens';
import { Segmented, Toggle } from '../pages/touch-kit';
import '../pages/touch.css';
import './boost-panel.css';
import { tipOf } from './notices';

/** The editor's draft as the host renders it (`Boost` plus the editor's own flags). */
export interface BoostDraft {
  isNew: boolean;
  name: string;
  site: string;
  css: string;
  js: string;
  /** When the script runs: `Boost.js_at`. */
  jsAt: 'start' | 'end';
  /** `Boost.tint`: 0xRRGGBB and 1 to 100 percent; null for none. */
  tint: { rgb: number; strength: number } | null;
  font: string;
  enabled: boolean;
  /** The element picker is running on the page. */
  zapping: boolean;
  /** The site pattern's error, empty when it parses (`Pattern::parse`). */
  error: string;
}

export type BoostText = 'name' | 'site' | 'css' | 'js' | 'font';
export type BoostAct = 'enabled' | 'zap' | 'done' | 'delete' | 'close';

/** wubble's own palette (0.6.6 BoostTints): the tint choices. */
export const TINTS = [
  ['Sky', color.sky], ['Lilac', color.lilac], ['Blush', color.blush],
  ['Mint', color.mint], ['Amber', color.amber], ['Abyss', color.abyss],
] as const;
const rgbOf = (hex: string) => parseInt(hex.slice(1), 16);
const DEFAULT_TINT = { rgb: rgbOf(color.sky), strength: 20 };

const RUNS = [{ id: 'start', label: 'At start' }, { id: 'end', label: 'When ready' }];

export function BoostPanel({ draft, shown, onText, onRuns, onTint, onAct }: {
  draft: BoostDraft; shown: boolean;
  onText(field: BoostText, text: string): void;
  onRuns(at: 'start' | 'end'): void;
  /** The tint to show now, or null for none; a strength of 0 is no tint, so the slider starts at 1. */
  onTint(tint: { rgb: number; strength: number } | null): void;
  onAct(name: BoostAct): void;
}) {
  if (!shown) return null;
  const text = (field: BoostText, label: string, placeholder: string, code = false) => {
    const Tag = code ? 'textarea' : 'input';
    return <Tag class={`wb-boost-field${code ? ' wb-boost-code' : ''}`} aria-label={label} placeholder={placeholder} spellcheck={false}
      value={draft[field]} onInput={e => onText(field, (e.currentTarget as HTMLInputElement).value)}
      onKeyDown={e => { if (e.key === 'Escape') { e.stopPropagation(); (e.currentTarget as HTMLElement).blur(); } }} />;
  };
  const group = (label: string, ...children: preact.ComponentChildren[]) =>
    <section class="wb-boost-group"><h3>{label}</h3>{children}</section>;
  const row = (title: string, control: preact.ComponentChildren) =>
    <div class="wb-boost-row"><span>{title}</span>{control}</div>;
  const tint = draft.tint;
  return <aside class="wb-boost wb-thick wb-glass" role="dialog" aria-label={draft.isNew ? 'New Boost' : 'Boost'}>
    <header class="wb-boost-top">
      <h2>{draft.isNew ? 'New Boost' : 'Boost'}</h2>
      <button class="wb-ib wb-press" aria-label="Close" onClick={() => onAct('close')}>×</button>
    </header>
    <div class="wb-boost-card">
      {row('On', <Toggle size="sm" label="On" on={draft.enabled} onChange={() => onAct('enabled')} />)}
      {row('Script runs', <Segmented label="Script runs" items={RUNS} value={draft.jsAt} onChange={id => onRuns(id as 'start' | 'end')} />)}
    </div>
    {group('Name', text('name', 'Name', 'Name'))}
    {group('Sites', text('site', 'Sites', 'example.com'),
      <p class={`wb-boost-note${draft.error ? ' danger' : ''}`}>{draft.error || 'example.com, *.example.com, https://example.com/docs/*'}</p>)}
    {group('CSS', text('css', 'Boost CSS', 'body { font-size: 18px }', true),
      <button class="tp-btn wb-press" onClick={() => onAct('zap')}><span class="tp-btn-body ghost">{draft.zapping ? 'Click an element…' : 'Zap an element'}</span></button>)}
    {group('Script (runs with the page’s rights)', text('js', 'Boost script', 'document.title = \'boosted\'', true))}
    <div class="wb-boost-card">
      {row('Tint', <Toggle size="sm" label="Tint" on={!!tint} onChange={on => onTint(on ? DEFAULT_TINT : null)} />)}
    </div>
    {tint && <section class="wb-boost-group">
      <div class="wb-boost-swatches" role="radiogroup" aria-label="Tint colour">
        {TINTS.map(([name, hex]) => <button key={name} class="wb-boost-swatch wb-press" role="radio" aria-label={name} {...tipOf(name)}
          aria-checked={rgbOf(hex) === tint.rgb} style={{ background: hex }}
          // the chosen swatch again is no tint (the host's rule in 0.6.6)
          onClick={() => onTint(rgbOf(hex) === tint.rgb ? null : { ...tint, rgb: rgbOf(hex) })} />)}
      </div>
      <label class="wb-boost-strength"><span>Strength</span>
        <input type="range" min={1} max={100} value={tint.strength}
          onInput={e => onTint({ ...tint, strength: Number((e.currentTarget as HTMLInputElement).value) })} />
        <output>{tint.strength}%</output></label>
    </section>}
    {group('Font', text('font', 'Font', 'Geist, serif, ...'))}
    <footer class="wb-boost-btns">
      {!draft.isNew && <button class="tp-btn wb-press" onClick={() => onAct('delete')}><span class="tp-btn-body ghost">Delete</span></button>}
      <button class="tp-btn wb-press" onClick={() => onAct('done')}><span class="tp-btn-body pri">Done</span></button>
    </footer>
  </aside>;
}
