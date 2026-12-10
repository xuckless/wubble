// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The list editor's interaction (src/pages/list-editor-machine.ts), ported with it from wubble 0.6.6's
// crates/wubble-core/src/controls/list_editor.rs tests: one row per assertion there, each a script of events from a
// fresh editor and what it must end in. Run with `npm --prefix shell test` (node's own runner; it strips the types).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { canAdd, canRemove, start, transition, type Caps, type Editor, type Effect, type Event, type Mode } from '../src/pages/list-editor-machine.ts';

const LIST: Caps = { adds: 'draft', removes: true, edits: true, confirmRemove: false, keep: 0 };
const SPACES: Caps = { adds: 'owner', removes: true, edits: true, confirmRemove: true, keep: 1 };
const READ_ONLY: Caps = { adds: 'none', removes: true, edits: false, confirmRemove: false, keep: 0 };

const E = {
  rows: (len: number): Event => ({ type: 'rows', len }), pick: (i: number): Event => ({ type: 'pick', i }),
  up: { type: 'up' } as Event, down: { type: 'down' } as Event, add: { type: 'add' } as Event,
  edit: (row: number | null): Event => ({ type: 'edit', row }), remove: { type: 'remove' } as Event,
  commit: { type: 'commit' } as Event, typed: { type: 'typed' } as Event, cancel: { type: 'cancel' } as Event,
  answer: (accepted: boolean, len: number): Event => ({ type: 'answer', accepted, len }),
};
const browse: Mode = { kind: 'browse' };
const draft = (row: number | null, refused = false): Mode => ({ kind: 'draft', row, refused });
const refusedNew = [E.add, E.commit, E.answer(false, 2)];

function run(caps: Caps, len: number, events: Event[]): [Editor, Effect[]] {
  let s = start(len);
  const out: Effect[] = [];
  for (const e of events) {
    const [next, fx] = transition(s, caps, e);
    s = next;
    if (fx) out.push(fx);
  }
  return [s, out];
}

/** name, caps, the list's length, the events, and what the editor ends in (only the fields given are checked). */
type Want = Partial<Editor> & { fx?: Effect[]; canAdd?: boolean; canRemove?: boolean };
const CASES: [string, Caps, number, Event[], Want][] = [
  // keys move the selection without wrapping
  ['Down with nothing selected picks the first', LIST, 3, [E.down], { selected: 0 }],
  ['Up with nothing selected picks the last', LIST, 3, [E.up], { selected: 2 }],
  ['Down stops at the last', LIST, 3, [E.down, E.down, E.down, E.down], { selected: 2 }],
  ['Up stops at the first', LIST, 3, [E.pick(1), E.up, E.up], { selected: 0 }],
  ['an empty list selects nothing', LIST, 0, [E.down], { selected: null }],
  // remove needs a selection, and the list keeps its place
  ['nothing selected: − is disabled', LIST, 3, [E.remove], { fx: [], canRemove: false }],
  ['the last row gone: the new last is selected', LIST, 3, [E.pick(2), E.remove, E.rows(2)], { fx: [{ type: 'remove', row: 2 }], selected: 1 }],
  ['the next row moves up under the selection', LIST, 3, [E.pick(0), E.remove, E.rows(2)], { fx: [{ type: 'remove', row: 0 }], selected: 0 }],
  ['the only row gone: nothing selected', LIST, 1, [E.pick(0), E.remove, E.rows(0)], { selected: null }],
  // + opens a draft, Enter sends it, the answer closes it
  ['+ opens a draft at the end', LIST, 2, [E.add], { mode: draft(null), fx: [], canAdd: false }],
  ['Enter sends the draft', LIST, 2, [E.add, E.commit], { mode: { kind: 'sent', row: null }, fx: [{ type: 'submit', row: null }] }],
  ['the added row is selected', LIST, 2, [E.add, E.commit, E.answer(true, 3)], { mode: browse, selected: 2, len: 3 }],
  // a refused draft stays open with its note until typed in
  ['a refused draft stays open', LIST, 2, refusedNew, { mode: draft(null, true) }],
  ['typing takes the refusal back', LIST, 2, [...refusedNew, E.typed], { mode: draft(null) }],
  ['Escape drops the draft', LIST, 2, [...refusedNew, E.cancel], { mode: browse }],
  // Enter and a double click edit in place
  ['Enter edits the selected row', LIST, 3, [E.pick(1), E.edit(null)], { mode: draft(1) }],
  ['a double click sends its row as a replacement', LIST, 3, [E.edit(2), E.commit], { fx: [{ type: 'submit', row: 2 }] }],
  ['the edited row stays selected', LIST, 3, [E.edit(2), E.commit, E.answer(true, 3)], { mode: browse, selected: 2, len: 3 }],
  ['a list that does not edit ignores Enter', READ_ONLY, 3, [E.pick(1), E.edit(null)], { mode: browse }],
  ['+ is disabled where nothing is added', READ_ONLY, 3, [E.add], { mode: browse, canAdd: false }],
  // a click elsewhere drops the draft, but not one sent
  ['a click on a row drops the draft', LIST, 3, [E.add, E.pick(0)], { mode: browse, selected: 0, len: 3 }],
  ['a click waits on a sent draft', LIST, 3, [E.add, E.commit, E.pick(0)], { mode: { kind: 'sent', row: null } }],
  // Spaces are added by the owner, then named in place
  ['+ asks the owner', SPACES, 2, [E.add], { mode: { kind: 'asked' }, fx: [{ type: 'askAdd' }] }],
  ['the new Space is selected and its name edited', SPACES, 2, [E.add, E.rows(3)], { mode: draft(2), selected: 2, len: 3 }],
  // removing a Space asks twice, and never the last
  ['the first − asks', SPACES, 2, [E.pick(1), E.remove], { mode: { kind: 'confirm' }, fx: [] }],
  ['the second − removes', SPACES, 2, [E.pick(1), E.remove, E.remove], { mode: browse, fx: [{ type: 'remove', row: 1 }] }],
  ['Escape takes the question back', SPACES, 2, [E.pick(1), E.remove, E.cancel], { mode: browse, fx: [] }],
  ['picking another row drops the question', SPACES, 2, [E.pick(1), E.remove, E.pick(0)], { mode: browse }],
  ['the last Space stays', SPACES, 1, [E.pick(0), E.remove], { fx: [], canRemove: false }],
  // a shorter list ends a draft on a row that went
  ['a draft on a row that went closes', LIST, 3, [E.edit(2), E.rows(2)], { mode: browse, selected: 1, len: 2 }],
  // wubble's: the cells 0.6.6's tests left implicit
  ['a row added under the question drops it', SPACES, 2, [E.pick(1), E.remove, E.rows(3)], { mode: browse, selected: 1, len: 3 }],
  ['Escape stops waiting for the owner', SPACES, 2, [E.add, E.cancel], { mode: browse }],
  ['keys wait while a draft is open', LIST, 3, [E.add, E.down], { mode: draft(null), selected: null }],
  ['− waits while a draft is open', LIST, 3, [E.pick(0), E.add, E.remove], { mode: draft(null), fx: [] }],
  ['Enter without a draft sends nothing', LIST, 2, [E.commit], { mode: browse, fx: [] }],
  ['an answer to nothing sent changes nothing', LIST, 2, [E.answer(true, 3)], { mode: browse, len: 2 }],
  ['a refused edit keeps its row', LIST, 3, [E.edit(1), E.commit, E.answer(false, 3)], { mode: draft(1, true), selected: 1 }],
];

for (const [name, caps, len, events, want] of CASES) {
  test(name, () => {
    const [s, fx] = run(caps, len, events);
    const got: Want = { mode: s.mode, selected: s.selected, len: s.len, fx, canAdd: canAdd(s, caps), canRemove: canRemove(s, caps) };
    for (const k of Object.keys(want) as (keyof Want)[]) assert.deepEqual(got[k], want[k], `${name}: ${k}`);
  });
}
