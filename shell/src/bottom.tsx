// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// BOTTOM (chrome://wubble/): the window behind the page. Mounted as the design's mountBrowser does
// (xuckless/the-wallpaper-project, pixl-playroom, d0dada2, src/wubble/browser/desktop.tsx): the tokens as CSS
// properties on a .wb host, the squeeze on everything in it. The desktop is the window's inside here
// (browser/desktop.tsx: the liquid and the window's glass); the window's own move, resize and minimise are the
// window manager's.
import './core/type.css';
import './core/wubble.css';
import './browser/browser.css';
import { render } from 'preact';
import { squeeze } from './core/squeeze';
import { tokenCss } from './core/tokens';
import { Desktop } from './browser/desktop';
import { createStore } from './browser/model';

const store = createStore();

const host = document.body;
host.className = 'wb wb-host wb-bottom';
host.style.cssText = tokenCss();
render(<Desktop store={store} />, host);
squeeze(host);
