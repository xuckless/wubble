// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The shell's pages, built for chrome://wubble (//wubble/webui.cc): index.html (BOTTOM), overlay.html (TOP) and
// little.html (a little window's BOTTOM).
// Shape from the design's vite.config.ts (xuckless/the-wallpaper-project, pixl-playroom, d0dada2): relative paths,
// JSX through tsconfig (react-jsx, preact). Changed: names without hashes, and files.json beside the output.
import { writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { defineConfig, type Plugin } from 'vite';

const root = import.meta.dirname;
const outDir = resolve(root, 'dist');

// files.json lists every file the build wrote: //wubble/BUILD.gn reads it for the embed action, so nothing is
// listed by hand.
const manifest: Plugin = {
  name: 'wubble-files',
  enforce: 'post',
  writeBundle(_, bundle) {
    writeFileSync(resolve(outDir, 'files.json'), JSON.stringify(Object.keys(bundle).sort(), null, 1) + '\n');
  },
};

export default defineConfig({
  base: './',
  root,
  publicDir: false,
  plugins: [manifest],
  build: {
    outDir,
    emptyOutDir: true,
    // the WebUI's policy allows no inline script: Chromium has modulepreload, so no polyfill either
    modulePreload: { polyfill: false },
    rolldownOptions: {
      input: { index: resolve(root, 'index.html'), overlay: resolve(root, 'overlay.html'), little: resolve(root, 'little.html'), start: resolve(root, 'start.html'), settings: resolve(root, 'settings.html'), list: resolve(root, 'list.html') },
      output: { entryFileNames: 'assets/[name].js', chunkFileNames: 'assets/[name].js', assetFileNames: 'assets/[name][extname]' },
    },
  },
});
