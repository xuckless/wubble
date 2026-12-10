// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-start/ (start.html): wubble's start page, Chrome's new tab page in hosted profiles. Mounted as the
// shell's pages are (bottom.tsx): the tokens as CSS properties on a .wb host, the squeeze on everything in it.
import './core/type.css';
import './core/wubble.css';
import { render } from 'preact';
import { squeeze } from './core/squeeze';
import { tokenCss } from './core/tokens';
import { StartPage } from './pages/start';

const host = document.body;
host.className = 'wb';
host.style.cssText = tokenCss();
render(<StartPage />, host);
squeeze(host);
