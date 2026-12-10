// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// chrome://wubble-settings/ (settings.html): wubble's settings page. Mounted as the shell's pages are (bottom.tsx): the
// tokens as CSS properties on a .wb host, the squeeze on everything in it; the page scrolls in the design's scroller,
// as its wubble:// pages do in its web view (browser/webview.tsx).
import './core/type.css';
import './core/wubble.css';
import { render } from 'preact';
import { squeeze } from './core/squeeze';
import { tokenCss } from './core/tokens';
import { Scroller } from './browser/scroller';
import { SettingsPage } from './pages/settings';

const host = document.body;
host.className = 'wb';
host.style.cssText = tokenCss();
render(<div class="st-scroll"><Scroller><SettingsPage /></Scroller></div>, host);
squeeze(host);
