// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// BOTTOM's and TOP's hints are the store's one tooltip (browser/notices.tsx tipOf), never a `title`: Chromium would draw
// its own over wubble's (and //wubble drops a shell view's tooltip, so the hint would be lost). The pages (pages/, in
// MIDDLE) keep their `title`s: a page's title is wubble's tooltip too, through the host (page-tooltips.patch).
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';

const SRC = new URL('../src/', import.meta.url);
const SHELL = [
  ...readdirSync(new URL('browser/', SRC)).filter(f => f.endsWith('.tsx')).map(f => `browser/${f}`),
  'bottom.tsx', 'overlay.tsx', 'little.tsx',
];

for (const file of SHELL) {
  test(`${file} has no title attribute`, () => {
    const lines = readFileSync(new URL(file, SRC), 'utf8').split('\n');
    const found = lines.flatMap((line, i) => /\stitle=/.test(line) ? [`${file}:${i + 1}: ${line.trim()}`] : []);
    assert.deepEqual(found, [], 'use tipOf(text) for a hint');
  });
}
