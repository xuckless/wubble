// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// An extension's side panel, a pane at the right of the pages: Chrome opens it (the action's click, sidePanel.open(),
// the extension's shortcut), the store holds the row (extpanel.rs, State.panel) and this draws its header, the
// extension's icon and name with a close button, over a card whose body is a hole: the host puts the extension's page in
// that box (layout.content {panel}, chrome.tsx). The look is the shell's cards (φ scale, lucide icons); its width
// follows the sheet's (--wb-extpanel-w, browser.css).
import type { Ref } from 'preact';
import { size } from '../core/tokens';
import { actions } from './extensions';
import { Icon } from './icons';

export function ExtPanel({ panel, body, onClose }: { panel: { id: string; name: string }; body: Ref<HTMLDivElement>; onClose(): void }) {
  const icon = actions.value.find(a => a.id === panel.id)?.icon;
  return <section class="wb-extpanel" aria-label={panel.name}>
    <header class="wb-extpanel-head">
      <span class="wb-ext wb-ext-icon">{icon ? <img src={icon} width={size.icon} height={size.icon} alt="" /> : <Icon name="puzzle" />}</span>
      <span class="wb-extpanel-name">{panel.name}</span>
      <button class="wb-ib wb-press" aria-label={`Close ${panel.name}`} title="Close" onClick={onClose}><Icon name="close" /></button>
    </header>
    <div class="wb-extpanel-body" ref={body} />
  </section>;
}
