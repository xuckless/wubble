// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The screenshot region picker in TOP, over the page: ported from wubble 0.6.6 (tag v0.6.6,
// crates/wubble-ui/ui/components/shot-overlay.slint with kit/overlay/b/b-marquee.slint and b-dock.slint, the owner's
// own). The page dims (.wb-scrim); a drag cuts a clear rectangle out of the dim, its rim the held split line and its
// size beside the corner in the slider's value bubble; a dock at the pane's foot offers the visible page, the full
// page or cancel instead, and goes while a drag is on so it never covers the region.
// Whether it shows is the store's (shot.rs Shot::Picking; `shown`, and `leaving` while it fades out); this file draws
// it and reports intents: the corners dragged (what they mean, their order, clamping and the smallest region, is
// shot.rs RectF::from_drag, the host's), a capture, a cancel. The pointer's position during a drag is the gesture's,
// not a surface's state.
import { useRef, useState } from 'preact/hooks';
import { Icon } from './icons';
import { tipOf } from './notices';

type Pt = { x: number; y: number };
/** The page's pane within TOP (a split shows several), logical px. */
export interface Pane { x: number; width: number }

export function ShotOverlay({ pane, leaving, onPick, onCapture, onCancel }: {
  pane: Pane; leaving: boolean;
  /** The corners dragged, in TOP's coordinates. */
  onPick(a: Pt, b: Pt): void;
  /** true: the full page, false: what the view shows. */
  onCapture(full: boolean): void;
  onCancel(): void;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<{ from: Pt; to: Pt } | null>(null);
  const at = (e: PointerEvent): Pt => {
    const r = root.current!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const end = (e: PointerEvent) => {
    if (e.button !== 0 || !drag) return;
    const { from } = drag;
    setDrag(null);
    onPick(from, at(e));
  };
  const rect = drag && {
    x0: Math.min(drag.from.x, drag.to.x), y0: Math.min(drag.from.y, drag.to.y),
    x1: Math.max(drag.from.x, drag.to.x), y1: Math.max(drag.from.y, drag.to.y),
  };
  const left = pane.x, right = pane.x + pane.width;
  const cls = `wb-scrim wb-shot${leaving ? ' wb-scrim-out' : ''}`;
  // each piece's `inset: auto` first (the scrim's is 0): set after its sides, it would clear them
  return <div ref={root} class="wb-shot-root" style={{ position: 'absolute', inset: 0 }}>
    {rect
      ? <>
        <div class={cls} style={{ inset: 'auto', left, width: pane.width, top: 0, height: Math.max(0, rect.y0) }} />
        <div class={cls} style={{ inset: 'auto', left, width: pane.width, top: rect.y1, bottom: 0 }} />
        <div class={cls} style={{ inset: 'auto', left, width: Math.max(0, rect.x0 - left), top: rect.y0, height: rect.y1 - rect.y0 }} />
        <div class={cls} style={{ inset: 'auto', left: rect.x1, width: Math.max(0, right - rect.x1), top: rect.y0, height: rect.y1 - rect.y0 }} />
        <div class="wb-shot-rim" style={{ left: rect.x0, top: rect.y0, width: rect.x1 - rect.x0, height: rect.y1 - rect.y0 }} />
        <output class="wb-shot-size" style={{ left: Math.max(left, rect.x1 - 56), top: rect.y1 + 8 }}>
          {Math.round(rect.x1 - rect.x0)} × {Math.round(rect.y1 - rect.y0)}
        </output>
      </>
      : <div class={cls} style={{ inset: 'auto', left, width: pane.width, top: 0, bottom: 0 }} />}
    <div
      class="wb-shot-area" style={{ position: 'absolute', left, width: pane.width, top: 0, bottom: 0, cursor: 'crosshair', touchAction: 'none' }}
      onPointerDown={(e) => { if (e.button !== 0) return; (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId); const p = at(e); setDrag({ from: p, to: p }); }}
      onPointerMove={(e) => { if (drag) setDrag({ from: drag.from, to: at(e) }); }}
      onPointerUp={end}
      onPointerCancel={() => setDrag(null)}
    />
    <div class="wb-shot-dock" role="toolbar" aria-label="Screenshot" data-hidden={drag ? '' : undefined}
      style={{ left: left + pane.width / 2 }} inert={!!drag}>
      <span class="wb-shot-hint">Drag to capture a region</span>
      <button class="wb-ib wb-press" aria-label="Visible page" {...tipOf('Visible page')} onClick={() => onCapture(false)}><Icon name="eye" /></button>
      <button class="wb-ib wb-press" aria-label="Full page" {...tipOf('Full page')} onClick={() => onCapture(true)}><Icon name="expand" /></button>
      <button class="wb-ib wb-press" aria-label="Cancel" {...tipOf('Cancel')} onClick={onCancel}><Icon name="close" /></button>
    </div>
  </div>;
}
