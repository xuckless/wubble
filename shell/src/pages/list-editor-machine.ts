// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble-core/src/controls/list_editor.rs): the list editor's interaction,
// one state value and one pure transition, the same table. It is local editing state (which row is picked, whether a
// draft is open), not a surface: what the list holds stays in the store, and the editor only asks its owner (Effect).
// shell/test/list-editor.test.ts carries that module's tests.
/**
 * The list editor's interaction (./list-editor.tsx): which row is selected, and whether a draft row (a new one at the
 * end, or a row edited in place) is open, waiting for its owner's answer, or confirming a removal.
 *
 * The owner answers a submitted draft: accepted (the list now holds it; the draft closes on that row) or refused (the
 * draft stays open, its note in coral). Rows are indices into the list as the owner shows it now; `len` its length.
 */

/** What the editor shows besides its rows. */
export type Mode =
  | { kind: 'browse' }
  /** The draft row is open: a new row at the end (`row: null`) or row `row` edited in place. `refused`: the owner
   *  turned the last submission down (its note shows). */
  | { kind: 'draft'; row: number | null; refused: boolean }
  /** The draft went to the owner; its answer closes it or opens it again. */
  | { kind: 'sent'; row: number | null }
  /** The owner was asked to add a row of its own making (`adds: 'owner'`); the list's next row is edited in place
   *  when it arrives. */
  | { kind: 'asked' }
  /** "−" was pressed once on the selected row; a second press removes it. */
  | { kind: 'confirm' };

export interface Editor { mode: Mode; selected: number | null; len: number }

/** What "+" does: nothing, opens a draft row at the end, or asks the owner to add a row (a Space with its default
 *  name) that is then edited. */
export type Adds = 'none' | 'draft' | 'owner';

/** What the owner lets the editor do. `edits`: Enter and a double click edit a row in place; `confirmRemove`: "−"
 *  needs a second press; `keep`: rows that always stay ("−" is disabled at this length or below: the last Space). */
export interface Caps { adds: Adds; removes: boolean; edits: boolean; confirmRemove: boolean; keep: number }

export type Event =
  /** The list's length changed. */
  | { type: 'rows'; len: number }
  /** A click on row `i`. */
  | { type: 'pick'; i: number }
  | { type: 'up' } | { type: 'down' }
  /** "+". */
  | { type: 'add' }
  /** A double click on row `row`, or Enter (`null`: the selected row). */
  | { type: 'edit'; row: number | null }
  /** "−", Delete or Backspace. */
  | { type: 'remove' }
  /** Enter in the draft. */
  | { type: 'commit' }
  /** Typing in the draft (its refusal note goes). */
  | { type: 'typed' }
  /** Escape. */
  | { type: 'cancel' }
  /** The owner's answer to the draft it was sent; `len` is the list's length with it. */
  | { type: 'answer'; accepted: boolean; len: number };

export type Effect =
  /** Remove row `row`. */
  | { type: 'remove'; row: number }
  /** Send the draft: a new row (`null`) or a replacement for row `row`. */
  | { type: 'submit'; row: number | null }
  /** Ask the owner to add a row of its own. */
  | { type: 'askAdd' };

export const start = (len: number): Editor => ({ mode: { kind: 'browse' }, selected: null, len });

const idle = (s: Editor) => s.mode.kind === 'browse' || s.mode.kind === 'confirm';
/** Whether "−" is enabled. */
export const canRemove = (s: Editor, caps: Caps) => caps.removes && s.len > caps.keep && s.selected !== null && idle(s);
/** Whether "+" is enabled. */
export const canAdd = (s: Editor, caps: Caps) => caps.adds !== 'none' && idle(s);

const browse = (selected: number | null, len: number): Editor => ({ mode: { kind: 'browse' }, selected, len });
const below = (i: number | null, len: number) => (i !== null && i < len ? i : null);

/** One step: the editor after `e`, and what it asks of its owner. Every rule is a case here: a new behaviour is a
 *  case (or a Mode), never a check in the widget. */
export function transition(s: Editor, caps: Caps, e: Event): [Editor, Effect | null] {
  const m = s.mode;
  switch (e.type) {
    case 'rows': {
      const { len } = e;
      const selected = s.selected === null ? null : below(s.selected, len) ?? (len > 0 ? len - 1 : null);
      if (m.kind === 'asked' && len > s.len) {
        const row = len - 1;
        return [{ mode: caps.edits ? { kind: 'draft', row, refused: false } : { kind: 'browse' }, selected: row, len }, null];
      }
      const gone = (m.kind === 'draft' || m.kind === 'sent') && m.row !== null && m.row >= len;
      const moved = m.kind === 'confirm' && (selected !== s.selected || len !== s.len);
      return [{ mode: gone || moved ? { kind: 'browse' } : m, selected, len }, null];
    }
    case 'pick':
      return e.i < s.len && m.kind !== 'sent' ? [browse(e.i, s.len), null] : [s, null];
    case 'up': case 'down': {
      if (!idle(s) || s.len === 0) return [s, null];
      const last = s.len - 1, down = e.type === 'down', i = s.selected;
      const selected = i === null ? (down ? 0 : last) : down ? Math.min(i + 1, last) : Math.max(i - 1, 0);
      return [browse(selected, s.len), null];
    }
    case 'add':
      if (!idle(s) || caps.adds === 'none') return [s, null];
      return caps.adds === 'draft'
        ? [{ ...s, mode: { kind: 'draft', row: null, refused: false } }, null]
        : [{ ...s, mode: { kind: 'asked' } }, { type: 'askAdd' }];
    case 'edit': {
      const i = e.row ?? s.selected;
      if (!idle(s) || !caps.edits || i === null || i >= s.len) return [s, null];
      return [{ mode: { kind: 'draft', row: i, refused: false }, selected: i, len: s.len }, null];
    }
    case 'remove': {
      if (!canRemove(s, caps)) return [s, null];
      const i = s.selected!;
      return caps.confirmRemove && m.kind === 'browse'
        ? [{ ...s, mode: { kind: 'confirm' } }, null]
        : [browse(i, s.len), { type: 'remove', row: i }];
    }
    case 'commit':
      return m.kind === 'draft' ? [{ ...s, mode: { kind: 'sent', row: m.row } }, { type: 'submit', row: m.row }] : [s, null];
    case 'typed':
      return m.kind === 'draft' && m.refused ? [{ ...s, mode: { ...m, refused: false } }, null] : [s, null];
    case 'cancel':
      return m.kind === 'draft' || m.kind === 'confirm' || m.kind === 'asked' ? [browse(s.selected, s.len), null] : [s, null];
    case 'answer':
      if (m.kind !== 'sent') return [s, null];
      if (!e.accepted) return [{ ...s, mode: { kind: 'draft', row: m.row, refused: true }, len: e.len }, null];
      return [browse(below(m.row ?? (e.len > 0 ? e.len - 1 : null), e.len), e.len), null];
  }
}
