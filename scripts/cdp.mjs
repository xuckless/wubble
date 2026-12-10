// node scripts/cdp.mjs PORT URLPREFIX METHOD PARAMS_JSON  -> prints the result JSON (scripts/shot.py runs it). Talks to the first target whose url
// starts with URLPREFIX (chrome://wubble/ is BOTTOM, chrome://wubble/overlay.html TOP).
const [port, prefix, method, params] = process.argv.slice(2);
const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const pick = targets.filter(t => t.url.startsWith(prefix)).sort((a, b) => b.url.length - a.url.length);
const target = prefix === 'chrome://wubble/' ? targets.find(t => t.url === 'chrome://wubble/') : pick[0];
if (!target) { console.error('no target', targets.map(t => `${t.type} ${t.url}`)); process.exit(2); }
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r, j) => { ws.onopen = r; ws.onerror = j; });
const reply = new Promise(r => { ws.onmessage = e => { const m = JSON.parse(e.data); if (m.id === 1) r(m); }; });
ws.send(JSON.stringify({ id: 1, method, params: JSON.parse(params || '{}') }));
const m = await reply;
console.log(JSON.stringify(m.result ?? m.error));
ws.close();
process.exit(0);
