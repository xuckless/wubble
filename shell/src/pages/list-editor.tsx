// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble-ui/ui/kit/controls/list-editor.slint, the owner's own; derived
// in docs/archive/cef-slint/fidelity/derived-review.md "List editor"): a list the user adds to and removes from,
// macOS's add / remove list in wubble's look. The design has none; this is 0.6.6's on the shell's φ scale:
// - the well: the settings card's material at the row radius, so it sits concentric in a card;
// - the header: the column titles as the settings group label, over the menu's rule;
// - the rows: the popover's rows, the first column in ink and the others in the row note's mist, a lead (the row's
//   icon, in its tint) when given; the hovered row takes the tap row's white, the selected one the menu's ONE
//   highlight gliding between rows; a `swatch` column leads with the row's colour as a dot;
// - the footer: + and − icon buttons parted by a hairline; − is disabled with nothing selected, or at `keep` rows.
// + opens a draft row at the end (a field per edited column: a text field, or a choice), Enter submits it, Escape
// drops it; the owner answers (`onSubmit`'s note, empty to accept) and a refused draft stays open with its note in
// coral, folding in under the rows. Keys: Up and Down move the selection, Delete and Backspace remove, Enter edits the
// selected row, Escape cancels; a double click edits. Roles: a list of list items, labelled buttons.
// Changed: the owner answers at once (the shell checks a draft before it dispatches the store's action), so a draft
// is sent and answered in one step; the selected row's own controls (`detail`) come under the well, as 0.6.6's Spaces
// card put them under its list. The interaction is ./list-editor-machine.ts.
import type { ComponentChildren } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { popover } from '../core/tokens';
import { Icon } from '../browser/icons';
import { canAdd, canRemove, start, transition, type Adds, type Caps, type Editor, type Event } from './list-editor-machine';
import '../browser/browser.css';
import './list-editor.css';

/** A column: its title, the draft field's placeholder, and for a choice its choices (the row's cell is the id). */
export interface Column { title: string; placeholder?: string; choices?: { id: string; label: string }[] }
/** A row: its key, a cell per column (the first names it: "Remove …"), its lead and the colour that tints the lead
 *  and the swatch. */
export interface Item { key: string; cells: string[]; lead?: ComponentChildren; tint?: string }

/** Why the owner refuses a draft: the note it shows (0.6.6 apply.rs Refusal::note). */
export const REFUSED = {
  blank: 'Type something to add',
  site: 'Needs a site, such as example.com',
  duplicate: 'Already in the list',
} as const;

interface Props {
  /** What the list holds, for a screen reader. */
  label: string;
  /** What + adds and − removes when nothing is selected ("a site"): the buttons' labels. */
  thing: string;
  columns: Column[];
  items: Item[];
  /** What + does (`Caps.adds`); a list edits in place when it adds drafts or rows of the owner's, unless `edits`. */
  adds?: Adds; edits?: boolean; confirmRemove?: boolean; keep?: number;
  /** How many leading columns the draft edits (the rest show the row's cells). */
  editColumns?: number;
  /** The column whose cell leads with the row's colour. */
  swatch?: number;
  /** What an empty list says. */
  empty?: string;
  /** What a second − will do (`confirmRemove`), in coral beside the buttons. */
  confirmNote?(row: number): string;
  onRemove(row: number): void;
  /** A draft: its cells, and the row it replaces (`null`: a new row). The note why it is refused, or '' to take it. */
  onSubmit?(cells: string[], row: number | null): string;
  /** + on a list whose owner adds the row (`adds: 'owner'`). */
  onAskAdd?(): void;
  /** The selected row's own controls, under the well. */
  detail?(row: number): ComponentChildren;
}

export function ListEditor(p: Props) {
  const { columns, items } = p;
  const adds = p.adds ?? 'draft';
  const caps: Caps = { adds, removes: true, edits: p.edits ?? adds !== 'none', confirmRemove: !!p.confirmRemove, keep: p.keep ?? 0 };
  const fields = Math.min(columns.length, p.editColumns ?? columns.length);
  const st = useRef<Editor>(start(items.length));
  const [, paint] = useState(0);
  const [draft, setDraft] = useState<string[]>([]);
  const [note, setNote] = useState('');
  const list = useRef<HTMLDivElement>(null), first = useRef<HTMLInputElement & HTMLSelectElement>(null);

  /** One event through the table; then what it asks of the owner, and the owner's answer to a draft. */
  const send = (e: Event) => {
    const was = st.current, [s, fx] = transition(was, caps, e);
    if (!fx && JSON.stringify(s) === JSON.stringify(was)) return;
    st.current = s;
    // a draft that opens starts from its row's cells, or empty (a choice at its first)
    if (s.mode.kind === 'draft' && was.mode.kind !== 'draft' && was.mode.kind !== 'sent') {
      const row = s.mode.row === null ? undefined : items[s.mode.row];
      setDraft(columns.map((c, j) => row?.cells[j] ?? c.choices?.[0]?.id ?? ''));
    }
    // the keys go back to the list when it leaves a draft or a question
    if (s.mode.kind === 'browse' && was.mode.kind !== 'browse') list.current?.focus();
    paint(n => n + 1);
    // (a row just added may not be in the list yet: nothing to remove there)
    if (fx?.type === 'remove' && items[fx.row]) p.onRemove(fx.row);
    if (fx?.type === 'askAdd') p.onAskAdd?.();
    if (fx?.type === 'submit') {
      const why = p.onSubmit?.(draft.map(c => c.trim()), fx.row) ?? '';
      setNote(why);
      send({ type: 'answer', accepted: !why, len: items.length + (fx.row === null && !why ? 1 : 0) });
    }
  };
  useLayoutEffect(() => send({ type: 'rows', len: items.length }), [items.length]);

  const s = st.current, m = s.mode;
  const drafting = m.kind === 'draft' || m.kind === 'sent';
  const editing = drafting ? m.row : null;
  const refused = m.kind === 'draft' && m.refused && !!note;
  // a row edited in place opens with its text selected: typing renames it
  useEffect(() => {
    if (m.kind !== 'draft' || m.refused) return;
    first.current?.focus();
    if (first.current instanceof HTMLInputElement) first.current.select();
  }, [m.kind, editing]);

  const leads = items.some(it => it.lead);
  const picked = s.selected === null ? undefined : items[s.selected];
  const shownCell = (c: Column, v: string) => c.choices?.find(x => x.id === v)?.label ?? v;
  const lead = (it?: Item) => leads && <span class="le-lead" style={{ color: it?.tint }}>{it?.lead}</span>;
  const cell = (it: Item | undefined, j: number) => <span key={j} class="le-cell">
    {j === p.swatch && it?.tint && <i class="le-sw" style={{ background: it.tint }} />}
    <span>{it ? shownCell(columns[j], it.cells[j] ?? '') : ''}</span>
  </span>;
  const edit = (j: number, v: string) => { setDraft(d => Object.assign([...d], { [j]: v })); send({ type: 'typed' }); };
  const fieldKeys = (e: KeyboardEvent) => {
    e.stopPropagation();
    if (e.key === 'Enter') { e.preventDefault(); send({ type: 'commit' }); }
    if (e.key === 'Escape') { e.preventDefault(); send({ type: 'cancel' }); }
  };
  const field = (c: Column, j: number) => <span key={j} class="le-cell">
    <label class="st-search wb-thin wb-film le-field">
      {c.choices
        ? <select ref={j === 0 ? first : undefined} value={draft[j]} aria-label={c.title} onChange={e => edit(j, e.currentTarget.value)} onKeyDown={fieldKeys}>
          {c.choices.map(x => <option key={x.id} value={x.id}>{x.label}</option>)}
        </select>
        : <input ref={j === 0 ? first : undefined} type="text" value={draft[j]} placeholder={c.placeholder ?? c.title} aria-label={c.title} spellcheck={false}
          onInput={e => edit(j, e.currentTarget.value)} onKeyDown={fieldKeys} />}
      {c.choices && <Icon name="chevron" size="sm" />}
    </label>
  </span>;
  const draftRow = (it?: Item) => <div key={it?.key ?? '\n'} class="le-row le-draft" role="listitem">
    {lead(it)}
    {columns.map((c, j) => j < fields ? field(c, j) : cell(it, j))}
  </div>;

  const keys = (e: KeyboardEvent) => {
    const event: Event | null = e.key === 'ArrowUp' ? { type: 'up' } : e.key === 'ArrowDown' ? { type: 'down' }
      : e.key === 'Delete' || e.key === 'Backspace' ? { type: 'remove' }
      : e.key === 'Enter' ? { type: 'edit', row: null }
      : e.key === 'Escape' && m.kind !== 'browse' ? { type: 'cancel' } : null;
    if (!event || e.target !== list.current) return;
    e.preventDefault(); e.stopPropagation();
    send(event);
  };

  return <>
    <div class="le">
      <div class="le-head" aria-hidden="true">{leads && <span class="le-lead" />}{columns.map(c => <span key={c.title} class="le-cell">{c.title}</span>)}</div>
      <div class="le-rule" />
      <div ref={list} class="le-rows" role="list" aria-label={p.label} tabIndex={0} onKeyDown={keys}>
        <span class={`tp-menu-hl${s.selected !== null && picked && !drafting ? ' on' : ''}`} aria-hidden="true"
          style={{ transform: `translateY(${(s.selected ?? 0) * popover.row}px)` }} />
        {items.map((it, i) => editing === i ? draftRow(it)
          : <div key={it.key} class="le-row" role="listitem" aria-selected={!drafting && s.selected === i}
            onClick={() => { send({ type: 'pick', i }); list.current?.focus(); }} onDblClick={() => send({ type: 'edit', row: i })}>
            {lead(it)}
            {columns.map((_, j) => cell(it, j))}
          </div>)}
        {drafting && editing === null && draftRow()}
        {!items.length && !drafting && <div class="le-row le-empty">{p.empty ?? 'None'}</div>}
      </div>
      <div class={`st-fold clip${refused ? ' open' : ''}`} aria-live="polite"><div class="st-fold-in"><div class="le-note">{refused && note}</div></div></div>
      <div class="le-rule" />
      <div class="le-foot">
        <button class="wb-ib wb-press" aria-label={`Add ${p.thing}`} title={`Add ${p.thing}`} disabled={!canAdd(s, caps)} onClick={() => send({ type: 'add' })}>
          <Icon name="plus" />
        </button>
        <span class="le-sep" aria-hidden="true" />
        <button class="wb-ib wb-press" aria-label={`Remove ${picked ? picked.cells[0] : p.thing}`} title="Remove" disabled={!canRemove(s, caps) || !picked} onClick={() => send({ type: 'remove' })}>
          <Icon name="minus" />
        </button>
        {m.kind === 'confirm' && picked && <span class="le-note">{p.confirmNote?.(s.selected!)}</span>}
      </div>
    </div>
    {s.selected !== null && picked && !drafting && p.detail?.(s.selected)}
  </>;
}
