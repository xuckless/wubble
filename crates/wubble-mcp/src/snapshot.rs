//! `read_page` and `read_text` as the relay answers them: Chrome's accessibility tree
//! (`Accessibility.getFullAXTree`'s nodes) flattened into items in reading order, one line each,
//! and text capped with a note. The line format is wubble's (tag v0.6.6 `host/agent.rs`).

use std::collections::HashMap;

use serde_json::Value;

/// Items `read_page` returns unless asked otherwise.
pub const READ_ITEMS: usize = 500;
/// Characters `read_text` returns unless asked otherwise.
pub const READ_CHARS: usize = 20_000;

/// Roles that name nothing of their own: their children are read in their place.
const SKIP: &[&str] = &[
    "generic",
    "none",
    "presentation",
    "InlineTextBox",
    "LineBreak",
    "RootWebArea",
];
/// Roles read even without a name or value: what a session acts on.
const CONTROLS: &[&str] = &[
    "button",
    "link",
    "textbox",
    "searchbox",
    "checkbox",
    "radio",
    "switch",
    "combobox",
    "listbox",
    "option",
    "menuitem",
    "menuitemcheckbox",
    "menuitemradio",
    "tab",
    "slider",
    "spinbutton",
    "img",
    "image",
];

/// One read item: what the page shows, and the DOM node its ref names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub role: String,
    pub name: String,
    pub value: String,
    pub level: Option<i64>,
    pub url: String,
    pub checked: Option<bool>,
    pub focused: bool,
    pub node: Option<i64>,
}

/// An element ref: the document generation it was read in and its DOM node (`e<gen>.<node>`).
pub fn element_ref(generation: u32, node: i64) -> String {
    format!("e{generation}.{node}")
}

/// The generation and node of a ref, if it is one.
pub fn parse_ref(r: &str) -> Option<(u32, i64)> {
    let (generation, node) = r.strip_prefix('e')?.split_once('.')?;
    Some((generation.parse().ok()?, node.parse().ok()?))
}

fn text(v: &Value, key: &str) -> String {
    v.pointer(&format!("/{key}/value"))
        .map(|v| match v {
            Value::String(s) => s.trim().to_owned(),
            Value::Null => String::new(),
            v => v.to_string(),
        })
        .unwrap_or_default()
}

fn property<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    node.get("properties")?
        .as_array()?
        .iter()
        .find(|p| p["name"] == name)?
        .pointer("/value/value")
}

fn item(node: &Value) -> Item {
    Item {
        role: text(node, "role"),
        name: text(node, "name"),
        value: text(node, "value"),
        level: property(node, "level").and_then(Value::as_i64),
        url: property(node, "url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        checked: property(node, "checked").and_then(|v| match v.as_str() {
            Some("true" | "mixed") => Some(true),
            Some("false") => Some(false),
            _ => v.as_bool(),
        }),
        focused: property(node, "focused").and_then(Value::as_bool) == Some(true),
        node: node.get("backendDOMNodeId").and_then(Value::as_i64),
    }
}

/// The tree's items in reading order, from the node of DOM node `within` (the whole page when
/// `None`): ignored and nameless structure is read through, and text repeating the name of the
/// item it is in is left out. `None` when `within` is not in the tree.
pub fn flatten(nodes: &[Value], within: Option<i64>) -> Option<Vec<Item>> {
    let by_id: HashMap<&str, &Value> = nodes
        .iter()
        .filter_map(|n| Some((n.get("nodeId")?.as_str()?, n)))
        .collect();
    let root = match within {
        Some(dom) => nodes
            .iter()
            .find(|n| n.get("backendDOMNodeId").and_then(Value::as_i64) == Some(dom))?,
        None => nodes.iter().find(|n| n.get("parentId").is_none())?,
    };
    let mut out = Vec::new();
    // (node, the name of the nearest item above it), children pushed in reverse
    let mut stack = vec![(root, String::new())];
    while let Some((node, above)) = stack.pop() {
        let it = item(node);
        let ignored = node.get("ignored").and_then(Value::as_bool) == Some(true);
        let shown = !ignored
            && !SKIP.contains(&it.role.as_str())
            && (!it.name.is_empty()
                || !it.value.is_empty()
                || CONTROLS.contains(&it.role.as_str()))
            && !(it.role == "StaticText" && above.contains(&it.name));
        let name = if shown { it.name.clone() } else { above };
        if shown {
            out.push(it);
        }
        let children = node.get("childIds").and_then(Value::as_array);
        for child in children.into_iter().flatten().rev() {
            if let Some(c) = child.as_str().and_then(|id| by_id.get(id)) {
                stack.push((c, name.clone()));
            }
        }
    }
    Some(out)
}

/// An item's line: `- role [level] "name" value="…" url="…" checked|unchecked focused [ref=…]`.
pub fn line(item: &Item, generation: u32) -> String {
    let mut s = format!("- {}", item.role);
    if let Some(level) = item.level {
        s += &format!(" [{level}]");
    }
    if !item.name.is_empty() {
        s += &format!(" {:?}", item.name);
    }
    if !item.value.is_empty() {
        s += &format!(" value={:?}", item.value);
    }
    if !item.url.is_empty() {
        s += &format!(" url={:?}", item.url);
    }
    match item.checked {
        Some(true) => s += " checked",
        Some(false) => s += " unchecked",
        None => {}
    }
    if item.focused {
        s += " focused";
    }
    if let Some(node) = item.node {
        s += &format!(" [ref={}]", element_ref(generation, node));
    }
    s
}

/// The first `max` items' lines, with a note when there are more.
pub fn render(items: &[Item], generation: u32, max: usize) -> String {
    let mut lines: Vec<String> = items
        .iter()
        .take(max)
        .map(|i| line(i, generation))
        .collect();
    if items.len() > max {
        lines.push(format!(
            "[{max} of {} items: max_items raises the cap (default {READ_ITEMS}), ref reads one part]",
            items.len()
        ));
    }
    lines.join("\n")
}

/// `text` cut to `max` characters, with a note saying so.
pub fn capped(text: &str, max: usize) -> String {
    let total = text.chars().count();
    if total <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push_str(&format!(
        "\n[cut at {max} of {total} characters: max_chars raises the cap, ref reads one part]"
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(id: &str, parent: Option<&str>, role: &str, name: &str, kids: &[&str]) -> Value {
        let mut n = json!({
            "nodeId": id, "role": {"value": role}, "name": {"value": name}, "childIds": kids,
            "backendDOMNodeId": id.parse::<i64>().unwrap() + 100,
        });
        if let Some(p) = parent {
            n["parentId"] = json!(p);
        }
        n
    }

    fn tree() -> Vec<Value> {
        let mut link = node("4", Some("2"), "link", "Next", &["5"]);
        link["properties"] = json!([{"name": "url", "value": {"value": "http://a.test/2"}}]);
        let mut head = node("3", Some("2"), "heading", "Title", &[]);
        head["properties"] = json!([{"name": "level", "value": {"value": 1}}]);
        let mut field = node("6", Some("2"), "textbox", "", &[]);
        field["value"] = json!({"value": "hi"});
        field["properties"] = json!([
            {"name": "focused", "value": {"value": true}},
        ]);
        let mut hidden = node("8", Some("2"), "button", "Gone", &[]);
        hidden["ignored"] = json!(true);
        let mut check = node("9", Some("2"), "checkbox", "Agree", &[]);
        check["properties"] = json!([{"name": "checked", "value": {"value": "false"}}]);
        vec![
            node("1", None, "RootWebArea", "Page", &["2"]),
            node(
                "2",
                Some("1"),
                "generic",
                "",
                &["3", "4", "6", "7", "8", "9"],
            ),
            head,
            link,
            node("5", Some("4"), "StaticText", "Next", &[]),
            field,
            node("7", Some("2"), "StaticText", "Some text", &[]),
            hidden,
            check,
        ]
    }

    #[test]
    fn the_tree_reads_as_lines_in_order() {
        let items = flatten(&tree(), None).unwrap();
        assert_eq!(
            render(&items, 2, READ_ITEMS),
            [
                r#"- heading [1] "Title" [ref=e2.103]"#,
                r#"- link "Next" url="http://a.test/2" [ref=e2.104]"#,
                r#"- textbox value="hi" focused [ref=e2.106]"#,
                r#"- StaticText "Some text" [ref=e2.107]"#,
                r#"- checkbox "Agree" unchecked [ref=e2.109]"#,
            ]
            .join("\n"),
            "structure, ignored nodes and the link's own text are read through"
        );
        let within = flatten(&tree(), Some(104)).unwrap();
        assert_eq!(within.len(), 1, "one part: the link without its text");
        assert_eq!(flatten(&tree(), Some(999)), None);
    }

    #[test]
    fn caps_say_what_they_cut() {
        let items = flatten(&tree(), None).unwrap();
        let cut = render(&items, 1, 2);
        assert_eq!(cut.lines().count(), 3);
        assert!(cut.ends_with(
            "[2 of 5 items: max_items raises the cap (default 500), ref reads one part]"
        ));
        assert_eq!(capped("héllo", 5), "héllo");
        assert_eq!(
            capped("héllo", 2),
            "hé\n[cut at 2 of 5 characters: max_chars raises the cap, ref reads one part]"
        );
    }

    #[test]
    fn refs_round_trip() {
        assert_eq!(parse_ref(&element_ref(3, 42)), Some((3, 42)));
        for bad in ["", "e", "e1", "x1.2", "e1.x", "e-1.2"] {
            assert_eq!(parse_ref(bad), None, "{bad}");
        }
    }
}
