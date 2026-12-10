# Per-site reader rules

Site rules for reader mode, vendored unmodified (data only) from
https://github.com/phibrowser/phi-reader-rules at commit f738178fb928407873dc61057e831515509ec583,
22 site files in this directory, the schema in `../schema/rule.schema.json`. Licence: CC0 1.0
(`LICENSE` here). Rule semantics: that repository's README (host kinds exact > suffix > contains,
`pathPrefix` on a `/` boundary, `pathContains` outranks, `thread`, `expand`).

wubble bundles them and never fetches them: they are embedded with the page scripts
(`BUILD.gn`, `_page_scripts`) and read by `../../reader-rules.js`, which runs ahead of Readability
(`../../reader.js`). Rules with a `source` (a conversation fetched from a site's own endpoint)
are skipped: wubble has none of those capabilities. To update: copy the files from a newer commit
of that repository and change the commit above; do not edit the rule files.
