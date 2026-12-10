// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// BOTTOM of a little window (chrome://wubble/little.html): a link from another app, shown small, as Arc's Little Arc
// and Zen's little window (src/zen/little-window, MPL-2.0: one bar over the page). The design has none, so it is drawn
// with its kit: the lights, back, the address (centred, as Zen's), and "Open in wubble" (the page moves into the window
// last active as a row, unless a page still waits on it (a popup with an opener): little.adopt, then the store's LittleToSpace and MoveTab). The page goes in the web view box
// (layout.content); the bar moves the window.
import './core/type.css';
import './core/wubble.css';
import './browser/browser.css';
import { render } from 'preact';
import { useEffect, useLayoutEffect, useRef, useState } from 'preact/hooks';
import { box, request } from './bridge';
import { squeeze } from './core/squeeze';
import { tokenCss } from './core/tokens';
import { Lights, maximizeBox, useWindowDrag } from './browser/chrome';
import { Icon } from './browser/icons';
import { act, address, createStore, type Store } from './browser/model';

function Little({ store }: { store: Store }) {
  const tab = store.state.value.little;
  const page = useRef<HTMLDivElement>(null);
  const drag = useWindowDrag();
  useLayoutEffect(() => {
    const report = () => { if (page.current) request('layout.content', { ...box(page.current), ...maximizeBox() }); };
    const ro = new ResizeObserver(report);
    ro.observe(page.current!);
    report();
    return () => ro.disconnect();
  }, []);
  // a popup its opener still talks to (a sign-in) cannot become a row
  const [adoptable, setAdoptable] = useState(false);
  useEffect(() => { request<boolean>('little.adoptable').then(setAdoptable, () => setAdoptable(false)); }, [tab?.url]);
  const where = address(tab?.url ?? '');
  return <div class="wb-little" {...drag}>
    <div class="wb-little-bar" data-drag="">
      <Lights native={store.state.value.lights === 'Native'} />
      <button class="wb-ib wb-press" data-squeeze="" aria-label="Back" disabled={!tab?.back} onClick={act.back}><Icon name="back" /></button>
      <div class="wb-little-addr" data-drag="">{where.host}<span>{where.path}</span></div>
      {adoptable && <button class="wb-little-open wb-press" data-squeeze="" onClick={act.adopt}>Open in Wubble<Icon name="arrow" /></button>}
    </div>
    <div class="wb-main-in" ref={page} />
  </div>;
}

const store = createStore();
const host = document.body;
host.className = 'wb wb-host wb-bottom';
host.style.cssText = tokenCss();
render(<Little store={store} />, host);
squeeze(host);
