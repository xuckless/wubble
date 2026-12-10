// wubble's per-site reader rules (SPDX-License-Identifier: GPL-3.0-only): the matcher and the applier for
// the bundled rule files (reader/rules/*.json, CC0, Phi Browser's phi-reader-rules; schema in reader/schema/).
// Declared in the same function scope as reader.js, which tries a rule before Readability. Pure of the
// page except the DOM it is given, so scripts/reader-rules.test.mjs runs it against a small stand-in.
var wubbleRules = (function () {
  // exact > suffix > contains (Phi's precedence); a rule is {host, pathPrefix?, pathContains?, ...}
  var HOST_KINDS = [
    { rank: 3, test: /^[^*]+$/, match: function (rule, host) { return rule === host; } },
    {
      rank: 2,
      test: /^\*\./,
      match: function (rule, host) {
        var suffix = rule.slice(2);
        return host === suffix || host.endsWith("." + suffix);
      },
    },
    { rank: 1, test: /^\*.*\*$/, match: function (rule, host) { return host.indexOf(rule.slice(1, -1)) >= 0; } },
  ];

  // How a rule matches `where` ({host, path}): its rank as a sortable list, or null. pathContains outranks
  // everything, then the host kind, then the longer pathPrefix.
  function rank(rule, where) {
    var kind = HOST_KINDS.filter(function (k) { return k.test.test(rule.host); })[0];
    if (!kind || !kind.match(rule.host, where.host)) return null;
    var prefix = rule.pathPrefix;
    if (prefix && where.path !== prefix && where.path.indexOf(prefix.replace(/\/$/, "") + "/") !== 0) return null;
    if (rule.pathContains && where.path.indexOf(rule.pathContains) < 0) return null;
    return [rule.pathContains ? 1 : 0, kind.rank, prefix ? prefix.length : 0];
  }

  function better(a, b) {
    for (var i = 0; i < a.length; i++) if (a[i] !== b[i]) return a[i] > b[i];
    return false;
  }

  // Rules wubble can run: a `source` rule reads a site's own endpoint (a capability wubble does not have),
  // and forceRung pins another rung than this one.
  function usable(rule) {
    return !!rule.content && !rule.source && (!rule.forceRung || rule.forceRung === "rule");
  }

  // The best rule of `files` (the parsed rule files) for `url` ({hostname, pathname}), or null.
  function pick(files, url) {
    var where = { host: url.hostname.toLowerCase(), path: url.pathname };
    var best = null;
    var bestRank = null;
    files.forEach(function (file) {
      file.rules.filter(usable).forEach(function (rule) {
        var r = rank(rule, where);
        if (r && (!bestRank || better(r, bestRank))) {
          best = rule;
          bestRank = r;
        }
      });
    });
    return best;
  }

  function text(node) {
    return (node.textContent || "").replace(/\s+/g, " ").trim();
  }

  function first(root, selector) {
    return selector ? root.querySelector(selector) : null;
  }

  // A thread field: "@name" reads an attribute of the post, anything else is a selector run in it.
  function field(post, spec) {
    if (!spec) return "";
    if (spec.charAt(0) === "@") return (post.getAttribute(spec.slice(1)) || "").trim();
    var found = post.querySelector(spec);
    return found ? text(found) : "";
  }

  var MAX_DEPTH = 6;

  // Each post of a thread as a card: byline, then the post's own text; null when a `body` selector
  // finds nothing (a stale rule declines instead of showing the vote widgets).
  function thread(doc, posts, spec) {
    var out = doc.createElement("div");
    for (var i = 0; i < posts.length; i++) {
      var body = spec.body ? posts[i].querySelector(spec.body) : posts[i];
      if (!body) return null;
      var card = doc.createElement("section");
      var depth = Math.max(0, Math.min(MAX_DEPTH, parseInt(field(posts[i], spec.depth), 10) || 0));
      card.className = "wb-post wb-d" + depth;
      var by = [field(posts[i], spec.author), field(posts[i], spec.meta)].filter(Boolean).join(" · ");
      if (by) {
        var line = doc.createElement("p");
        line.className = "wb-byline";
        line.textContent = by;
        card.append(line);
      }
      card.append(body.cloneNode(true));
      out.append(card);
    }
    return out;
  }

  // Reads `rule` off `doc` (a copy of the page, which it takes apart): {content, title, byline, length},
  // or null when the rule finds too little (under a tenth of the page's text) so Readability gets its turn.
  function read(doc, rule) {
    var found = Array.prototype.slice.call(doc.querySelectorAll(rule.content.join(",")));
    // document order, without the matches inside another match
    var roots = found.filter(function (n) {
      return !found.some(function (o) { return o !== n && o.contains(n); });
    });
    var pageLength = text(doc.body || doc.documentElement).length;
    var content = rule.thread ? thread(doc, roots, rule.thread) : null;
    if (!content) {
      if (rule.thread) return null;
      content = doc.createElement("div");
      roots.forEach(function (n) { content.append(n.cloneNode(true)); });
    }
    if (rule.strip && rule.strip.length) {
      Array.prototype.slice.call(content.querySelectorAll(rule.strip.join(","))).forEach(function (n) { n.remove(); });
    }
    var length = text(content).length;
    if (!length || length < pageLength / 10) return null;
    var title = first(doc, rule.title);
    var byline = first(doc, rule.byline);
    return {
      content: content,
      title: (title && text(title)) || doc.title,
      byline: byline ? text(byline) : "",
      length: length,
    };
  }

  // Clicks the rule's `expand` controls on the live page (read-more buttons), before it is copied.
  function expand(doc, rule) {
    (rule.expand || []).forEach(function (selector) {
      Array.prototype.slice.call(doc.querySelectorAll(selector)).forEach(function (n) { n.click(); });
    });
  }

  return { pick: pick, read: read, expand: expand };
})();
