// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// A shell page's one bridge to its window host (//wubble/webui.cc, WubbleHostView::Call in host_view.cc):
// request(op, args) resolves with the host's reply, on(topic, fn) hears its events. Ported from the shape of Ardia
// v0.2.50's host-bootstrap.js (engine/ardiacore-linux/src/ardia/linux/bootstrap.js: __ardiaReply, __ardiaEvent),
// Copyright 2026 Mantra Patel, Apache-2.0.

declare global {
  interface Window {
    __wubbleReply(id: number, ok: boolean, value: unknown): void;
    __wubbleEvent(topic: string, payload: unknown): void;
  }
  const chrome: { send(message: string, args: unknown[]): void };
}

const pending = new Map<number, { resolve(value: unknown): void; reject(error: Error): void }>();
const listeners = new Map<string, ((payload: never) => void)[]>();
let next = 0;

window.__wubbleReply = (id, ok, value) => {
  const call = pending.get(id);
  pending.delete(id);
  if (call) ok ? call.resolve(value) : call.reject(new Error(String(value)));
};
window.__wubbleEvent = (topic, payload) => (listeners.get(topic) ?? []).forEach(fn => fn(payload as never));

export function request<T = unknown>(op: string, args: object = {}): Promise<T> {
  const id = ++next;
  return new Promise((resolve, reject) => {
    pending.set(id, { resolve: resolve as (value: unknown) => void, reject });
    chrome.send('wubbleRequest', [id, op, args]);
  });
}

export function on<T>(topic: string, fn: (payload: T) => void) {
  listeners.set(topic, [...(listeners.get(topic) ?? []), fn as (payload: never) => void]);
}

/** Something the host keeps: `fn` hears it now (the reply to `op`) and every time it changes (event `topic`). */
export function watch<T>(op: string, topic: string, fn: (value: T) => void) {
  on(topic, fn);
  request<T>(op).then(fn);
}

/** An element's box as the host reads it (ParsePane): its rect in CSS px (DIPs) and its corner radii. */
export function box(element: Element) {
  const rect = element.getBoundingClientRect();
  const style = getComputedStyle(element);
  const px = (value: string) => parseFloat(value) || 0;
  return {
    rect: { x: rect.x, y: rect.y, width: rect.width, height: rect.height },
    radii: {
      upperLeft: px(style.borderTopLeftRadius),
      upperRight: px(style.borderTopRightRadius),
      lowerRight: px(style.borderBottomRightRadius),
      lowerLeft: px(style.borderBottomLeftRadius),
    },
  };
}
