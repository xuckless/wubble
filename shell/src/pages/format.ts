// Copyright 2026 The wubble Authors. Licensed under GPL-3.0-only.
//
// The list pages' pure formatters (0.6.6's DayLabel/format_local_time/sizes), in their own module
// so the tests run them without the pages' Preact and CSS.

/** A day header (0.6.6 DayLabel): "Today", "Yesterday", "Mon, 3 Nov 2026"; the local day of `ms`. */
export function dayOf(ms: number, now = Date.now()) {
  const day = (t: number) => new Date(t).toDateString();
  // calendar yesterday, not now - 24h: on the spring-forward day (23h) 24h back is the day before yesterday
  const y = new Date(now);
  y.setDate(y.getDate() - 1);
  if (day(ms) === day(now)) return 'Today';
  if (day(ms) === day(y.getTime())) return 'Yesterday';
  return new Date(ms).toLocaleDateString(undefined, { weekday: 'short', day: 'numeric', month: 'short', year: 'numeric' });
}

/** Local wall-clock time (0.6.6 format_local_time). */
export const timeOf = (ms: number) => new Date(ms).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });

/** Sizes as a file manager shows them. */
export function bytes(n: number) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1000 && i < units.length - 1) { n /= 1000; i++; }
  return `${i ? n.toFixed(n < 10 ? 1 : 0) : n} ${units[i]}`;
}
