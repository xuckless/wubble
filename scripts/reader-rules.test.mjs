// Tests the reader's per-site rules (engine/src/wubble/scripts/reader-rules.js) against the bundled rule files
// and a small stand-in DOM (tags, .class, #id and comma lists only). No browser: `node --test scripts/reader-rules.test.mjs`.
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import test from "node:test";

const scripts = new URL("../engine/src/wubble/scripts/", import.meta.url);
const rules = new Function(`${readFileSync(new URL("reader-rules.js", scripts), "utf8")}; return wubbleRules;`)();
const dir = new URL("reader/rules/", scripts);
const files = readdirSync(dir).filter((f) => f.endsWith(".json")).map((f) => JSON.parse(readFileSync(new URL(f, dir), "utf8")));
const at = (href) => new URL(href);
const file = (...r) => ({ rules: r });

const MATCH = [
  ["wikipedia article", files, "https://en.wikipedia.org/wiki/Reading", "*.wikipedia.org"],
  ["wikipedia outside /wiki", files, "https://en.wikipedia.org/w/index.php", undefined],
  ["suffix matches the bare host", files, "https://paulgraham.com/greatwork.html", "*.paulgraham.com"],
  ["stackoverflow questions", files, "https://stackoverflow.com/questions/1/x", "stackoverflow.com"],
  ["pathPrefix is a / boundary", [file({ host: "a.com", pathPrefix: "/blog", content: ["p"] })], "https://a.com/blogroll", undefined],
  ["pathPrefix matches its subtree", [file({ host: "a.com", pathPrefix: "/blog", content: ["p"] })], "https://a.com/blog/x", "a.com"],
  ["exact beats suffix beats contains", [file({ host: "*a*", content: ["p"], n: 1 }, { host: "*.a.com", content: ["p"], n: 2 }, { host: "x.a.com", content: ["p"], n: 3 })], "https://x.a.com/", "x.a.com"],
  ["longer prefix wins", [file({ host: "a.com", pathPrefix: "/b", content: ["p"], n: 1 }, { host: "a.com", pathPrefix: "/b/c", content: ["p"], n: 2 })], "https://a.com/b/c/d", "a.com"],
  ["pathContains outranks an exact host", [file({ host: "*.a.com", pathContains: "/comments/", content: ["p"], n: 1 }, { host: "x.a.com", content: ["p"], n: 2 })], "https://x.a.com/r/comments/1", "*.a.com"],
  ["pathContains must be present", [file({ host: "*.a.com", pathContains: "/comments/", content: ["p"] })], "https://x.a.com/r/", undefined],
  ["a source rule is skipped", files, "https://docs.google.com/document/d/abc/edit", undefined],
  ["forceRung readability is skipped", [file({ host: "a.com", content: ["p"], forceRung: "readability" })], "https://a.com/", undefined],
  ["host is case-blind", [file({ host: "a.com", content: ["p"] })], "https://A.COM/", "a.com"],
];
for (const [name, set, href, host] of MATCH) {
  test(`pick: ${name}`, () => assert.equal(rules.pick(set, at(href))?.host, host));
}
test("pick: precedence picks the named rows", () => {
  const set = [file({ host: "*a*", content: ["p"], n: 1 }, { host: "*.a.com", content: ["p"], n: 2 }, { host: "x.a.com", content: ["p"], n: 3 })];
  assert.equal(rules.pick(set, at("https://x.a.com/")).n, 3);
  assert.equal(rules.pick(set, at("https://y.a.com/")).n, 2);
  assert.equal(rules.pick(set, at("https://zzabzz.org/")).n, 1);
  assert.equal(rules.pick(set, at("https://zzzz.org/")), null);
});

// A stand-in DOM.
class Node {
  constructor(tag, attrs = {}, kids = [], text = "") {
    Object.assign(this, { tag, attrs, kids, own: text, parent: null });
    kids.forEach((k) => (k.parent = this));
  }
  get className() { return this.attrs.class || ""; }
  set className(v) { this.attrs.class = v; }
  get textContent() { return this.own + this.kids.map((k) => k.textContent).join(" "); }
  set textContent(v) { this.own = v; this.kids = []; }
  get title() { return this.titleText; }
  getAttribute(n) { return this.attrs[n] ?? null; }
  append(...ns) { ns.forEach((n) => { n.parent = this; this.kids.push(n); }); }
  remove() { this.parent.kids = this.parent.kids.filter((k) => k !== this); }
  contains(n) { return n === this || this.kids.some((k) => k.contains(n)); }
  cloneNode() { return new Node(this.tag, { ...this.attrs }, this.kids.map((k) => k.cloneNode()), this.own); }
  is(sel) {
    return sel.split(",").some((part) => {
      const [, tag, rest] = /^\s*([a-z0-9-]*)(.*)$/.exec(part);
      return (!tag || tag === this.tag) && [...rest.matchAll(/([.#])([\w-]+)/g)].every(([, k, v]) => k === "." ? this.className.split(" ").includes(v) : this.attrs.id === v);
    });
  }
  querySelectorAll(sel) { return this.kids.flatMap((k) => [...(k.is(sel) ? [k] : []), ...k.querySelectorAll(sel)]); }
  querySelector(sel) { return this.querySelectorAll(sel)[0] ?? null; }
}
const el = (tag, attrs, kids, text) => new Node(tag, attrs, kids, text);
const page = (...kids) => {
  const body = el("body", {}, kids);
  const doc = new Node("html", {}, [body]);
  Object.assign(doc, { body, titleText: "Page title", createElement: (t) => el(t) });
  return doc;
};
const prose = "Some long article text. ".repeat(10);

test("read: content roots join in document order, nested matches once, strip applied", () => {
  const doc = page(
    el("nav", {}, [], "menu ".repeat(5)),
    el("div", { class: "a" }, [el("p", { class: "ad" }, [], "buy"), el("div", { class: "a" }, [], "inner")], prose),
    el("div", { class: "b" }, [], prose),
  );
  const out = rules.read(doc, { content: [".b", ".a"], strip: [".ad"] });
  assert.deepEqual(out.content.kids.map((k) => k.className), ["a", "b"]);
  assert.ok(!out.content.textContent.includes("buy"));
  assert.equal(out.title, "Page title");
});

test("read: title and byline selectors", () => {
  const doc = page(el("h1", {}, [], "Headline"), el("span", { class: "by" }, [], "Ann"), el("div", { class: "a" }, [], prose));
  const out = rules.read(doc, { content: [".a"], title: "h1", byline: ".by" });
  assert.equal([out.title, out.byline].join("|"), "Headline|Ann");
});

test("read: declines when the content is missing or a sliver of the page", () => {
  const doc = page(el("div", { class: "x" }, [], "tiny"), el("div", { class: "rest" }, [], prose.repeat(5)));
  assert.equal(rules.read(doc, { content: [".none"] }), null);
  assert.equal(rules.read(doc, { content: [".x"] }), null);
});

test("read: a thread makes a card per post, byline from selector and attribute, depth capped", () => {
  const post = (author, depth, text) => el("div", { class: "post", author, depth }, [el("div", { class: "t" }, [], text)]);
  const doc = page(post("ann", "2", prose), post("bob", "99", prose));
  const spec = { body: ".t", author: "@author", depth: "@depth" };
  const out = rules.read(doc, { content: [".post"], thread: spec });
  assert.deepEqual(out.content.kids.map((k) => k.className), ["wb-post wb-d2", "wb-post wb-d6"]);
  assert.equal(out.content.kids[0].kids[0].textContent, "ann");
  assert.equal(rules.read(doc, { content: [".post"], thread: { ...spec, body: ".gone" } }), null);
});

test("expand: clicks every match", () => {
  const clicked = [];
  const btn = el("button", { class: "more" });
  btn.click = () => clicked.push(1);
  rules.expand(page(btn, btn), { expand: [".more"] });
  assert.equal(clicked.length, 2);
});
