// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The list pages' formatters (src/pages/format.ts): one row per case. Run with
// `npm --prefix shell test`. The DST rows only bite under a DST timezone
// (TZ=America/New_York); elsewhere they still pass as plain calendar days.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { bytes, dayOf } from '../src/pages/format.ts';

const at = (y: number, m: number, d: number, h = 12) => new Date(y, m, d, h).getTime();

/** name, the visit, now, what its day header reads. */
const DAYS: [string, number, number, string][] = [
  ['today', at(2026, 2, 9, 0), at(2026, 2, 9, 23), 'Today'],
  ['yesterday, ordinary day', at(2026, 2, 8, 23), at(2026, 2, 9, 0), 'Yesterday'],
  ['yesterday across spring-forward (the day is 23h)', at(2026, 2, 8, 23), at(2026, 2, 9, 0), 'Yesterday'],
  ['yesterday across fall-back (the day is 25h)', at(2026, 10, 1, 23), at(2026, 10, 2, 0), 'Yesterday'],
  ['yesterday across a month boundary', at(2026, 1, 28, 23), at(2026, 2, 1, 0), 'Yesterday'],
  ['yesterday on leap day', at(2024, 1, 29, 23), at(2024, 2, 1, 0), 'Yesterday'],
  ['two days ago is a date, not Yesterday', at(2026, 2, 7, 12), at(2026, 2, 9, 12), 'Sat, Mar 7, 2026'],
  ['tomorrow is a date, not Today', at(2026, 2, 10, 12), at(2026, 2, 9, 12), 'Tue, Mar 10, 2026'],
];

test('dayOf names today, yesterday (by calendar day) and other days', () => {
  for (const [name, ms, now, want] of DAYS) assert.equal(dayOf(ms, now), want, name);
});

test('bytes scales by 1000 with one decimal past the first unit', () => {
  const cases: [number, string][] = [
    [0, '0 B'], [999, '999 B'], [1000, '1.0 KB'], [1536, '1.5 KB'], [1_000_000, '1.0 MB'], [2_500_000_000, '2.5 GB'],
  ];
  for (const [n, want] of cases) assert.equal(bytes(n), want, `${n}`);
});
