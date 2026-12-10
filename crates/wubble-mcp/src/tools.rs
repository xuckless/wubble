//! The tool table as data (docs/research/mcp-server.md section 0 and 4): name, description,
//! arguments, annotations. The JSON Schema served by `tools/list` and the argument validation in
//! `tools/call` are both generated from these rows, so the two cannot drift.

use serde_json::{Map, Value, json};

use crate::call::{
    AgentCall, Args, ButtonKind, Direction, DragTo, NavTarget, Secret, WaitCondition,
};

#[derive(Clone, Copy, Debug)]
pub enum Ty {
    Str,
    /// An integer in `min..=max`.
    Int(u32, u32),
    Bool,
    StrList,
    Enum(&'static [&'static str]),
}

#[derive(Clone, Copy, Debug)]
pub struct Arg {
    pub name: &'static str,
    pub ty: Ty,
    pub required: bool,
    pub doc: &'static str,
}

/// MCP tool annotations: hints for the harness's own permission UI, never enforced by wubble.
#[derive(Clone, Copy, Debug)]
pub struct Annotations {
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub open_world: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub args: &'static [Arg],
    pub annotations: Annotations,
    /// Groups of argument names of which exactly one must be present (e.g. `navigate`'s target).
    pub one_of: &'static [&'static str],
    /// Builds the call from arguments `validate` has accepted.
    pub(crate) build: fn(&Args) -> Result<AgentCall, String>,
}

const fn arg(name: &'static str, ty: Ty, required: bool, doc: &'static str) -> Arg {
    Arg {
        name,
        ty,
        required,
        doc,
    }
}

const SESSION: Arg = arg(
    "session",
    Ty::Str,
    true,
    "Session handle from start_session.",
);
const TAB: Arg = arg(
    "tab",
    Ty::Str,
    true,
    "Tab handle from list_tabs or open_tab.",
);
const REF: Arg = arg(
    "ref",
    Ty::Str,
    true,
    "Element ref from read_page (stale after a navigation).",
);

const READ: Annotations = Annotations {
    read_only: true,
    destructive: false,
    idempotent: true,
    open_world: false,
};
const READ_WEB: Annotations = Annotations {
    open_world: true,
    ..READ
};
const ACT: Annotations = Annotations {
    read_only: false,
    destructive: true,
    idempotent: false,
    open_world: true,
};
const UI: Annotations = Annotations {
    destructive: false,
    open_world: false,
    ..ACT
};

/// `fill_secret`'s parts by name (`Secret::ALL`).
const SECRETS: [&str; 2] = [Secret::ALL[0].0, Secret::ALL[1].0];

/// A canvas point: from the canvas's top-left, CSS px.
const X: Arg = arg(
    "x",
    Ty::Int(0, 100_000),
    false,
    "Only for a <canvas> ref: a point from its box's top-left (CSS px, as getBoundingClientRect has it), with y. Else the element's centre.",
);
const Y: Arg = arg("y", Ty::Int(0, 100_000), false, "With x.");

fn button(a: &Args) -> ButtonKind {
    match a.str("button").as_deref() {
        Some("right") => ButtonKind::Right,
        Some("middle") => ButtonKind::Middle,
        _ => ButtonKind::Left,
    }
}

pub static TOOLS: &[Tool] = &[
    Tool {
        name: "start_session",
        description: "Start here. Opens a tab in the browser's Agent space and returns the session \
            handle and that tab's handle, which every other tool takes. The first call connects to \
            the browser, which asks its owner on screen to allow it, so it may block until they \
            answer, often for minutes (allow a long tool timeout; progress notifications come \
            every few seconds if you pass a progressToken). Fails when the browser does not host \
            agent sessions (its setting is off) or the owner refuses.",
        args: &[
            arg(
                "purpose",
                Ty::Str,
                true,
                "Why the session is needed, shown to the user.",
            ),
            arg(
                "sites",
                Ty::StrList,
                false,
                "Sites navigate and open_tab may load (hosts, with their subdomains; *.host only \
                them; empty: any http(s) site). Only those two calls are held to them: a link, \
                script, form or redirect may still go elsewhere.",
            ),
            arg(
                "secrets",
                Ty::StrList,
                false,
                "Not needed: fill_secret asks the user per site, at the first fill there. Ignored.",
            ),
            arg(
                "headless",
                Ty::Bool,
                false,
                "Ignored: the session's tabs are background tabs of the user's window.",
            ),
        ],
        annotations: UI,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::StartSession {
                purpose: a.req("purpose")?,
                sites: a.list("sites"),
                secrets: a.list("secrets"),
                headless: a.bool("headless"),
            })
        },
    },
    Tool {
        name: "stop_session",
        description: "End a session. Its tabs close, unless keep_tabs leaves them to the user as \
            ordinary tabs of the Agent space. Closing the connection ends the session as without \
            keep_tabs: to hand work over, call this with keep_tabs first.",
        args: &[
            SESSION,
            arg(
                "keep_tabs",
                Ty::Bool,
                false,
                "Leave the tabs open for the user (the handle dies either way).",
            ),
        ],
        annotations: Annotations {
            read_only: false,
            destructive: true,
            idempotent: true,
            open_world: false,
        },
        one_of: &[],
        build: |a| {
            Ok(AgentCall::StopSession {
                session: a.session()?,
                keep_tabs: a.bool("keep_tabs"),
            })
        },
    },
    Tool {
        name: "request_more",
        description: "Add sites to the session's sites (what navigate and open_tab may load), as \
            start_session's: the user is asked in Wubble (blocks until they answer: allow a long \
            tool timeout), and they are added once allowed. A session with no sites may load any \
            http(s) site already, and nothing is asked. Returns the sites added and the session's \
            sites.",
        args: &[
            SESSION,
            arg(
                "sites",
                Ty::StrList,
                false,
                "Sites to add: where the session's tabs may go, not what pages may fetch.",
            ),
            arg(
                "secrets",
                Ty::StrList,
                false,
                "Not needed: fill_secret asks the user per site. Ignored.",
            ),
        ],
        annotations: UI,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::RequestMore {
                session: a.session()?,
                sites: a.list("sites"),
                secrets: a.list("secrets"),
            })
        },
    },
    Tool {
        name: "navigate",
        description: "Load a URL in a tab, or go back, forward or reload; returns once the new \
            page has loaded. A URL off the session's sites is refused.",
        args: &[
            SESSION,
            TAB,
            arg("url", Ty::Str, false, "http(s) URL to load."),
            arg(
                "action",
                Ty::Enum(&["back", "forward", "reload"]),
                false,
                "History action.",
            ),
        ],
        annotations: ACT,
        one_of: &["url", "action"],
        build: |a| {
            Ok(AgentCall::Navigate {
                session: a.session()?,
                tab: a.tab()?,
                target: match (a.str("url"), a.str("action").as_deref()) {
                    (Some(u), _) => NavTarget::Url(u),
                    (_, Some("back")) => NavTarget::Back,
                    (_, Some("forward")) => NavTarget::Forward,
                    _ => NavTarget::Reload,
                },
            })
        },
    },
    Tool {
        name: "read_page",
        description: "The page's accessibility tree as flat items in reading order: role, name, \
            value, state, a link's target, and a ref for the other tools. Names are given whole. \
            A cut list ends with a note of how many items there are.",
        args: &[
            SESSION,
            TAB,
            arg("ref", Ty::Str, false, "Limit to this element's subtree."),
            arg(
                "max_items",
                Ty::Int(1, 10_000),
                false,
                "Cap on returned items (default 500).",
            ),
        ],
        annotations: READ_WEB,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::ReadPage {
                session: a.session()?,
                tab: a.tab()?,
                within: a.eref("ref"),
                max_items: a.int("max_items"),
            })
        },
    },
    Tool {
        name: "read_text",
        description: "The page's text as it is rendered (innerText), or one element's text by \
            ref. Capped, with a note when cut.",
        args: &[
            SESSION,
            TAB,
            arg("ref", Ty::Str, false, "Only this element's text."),
            arg(
                "max_chars",
                Ty::Int(100, 200_000),
                false,
                "Cap on returned characters (default 20000).",
            ),
        ],
        annotations: READ_WEB,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::ReadText {
                session: a.session()?,
                tab: a.tab()?,
                within: a.eref("ref"),
                max_chars: a.int("max_chars"),
            })
        },
    },
    Tool {
        name: "click",
        description: "Click an element by ref: scrolled into view first, clicked at the centre \
            of its visible box.",
        args: &[
            SESSION,
            TAB,
            REF,
            arg(
                "button",
                Ty::Enum(&["left", "right", "middle"]),
                false,
                "Default left.",
            ),
            arg(
                "count",
                Ty::Int(1, 3),
                false,
                "Click count (2 for a double click). Default 1.",
            ),
            X,
            Y,
        ],
        annotations: ACT,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::Click {
                session: a.session()?,
                tab: a.tab()?,
                target: a.target()?,
                at: a.offset("x", "y")?,
                button: button(a),
                count: a.int("count").unwrap_or(1),
            })
        },
    },
    Tool {
        name: "hover",
        description: "Move the pointer over an element by ref (scrolled into view first).",
        args: &[SESSION, TAB, REF, X, Y],
        annotations: Annotations {
            destructive: false,
            ..ACT
        },
        one_of: &[],
        build: |a| {
            Ok(AgentCall::Hover {
                session: a.session()?,
                tab: a.tab()?,
                target: a.target()?,
                at: a.offset("x", "y")?,
            })
        },
    },
    Tool {
        name: "drag",
        description: "Press on an element by ref, move to another element (to_ref) or, inside \
            a <canvas>, to a point of it (to_x, to_y), and release: the pointer's own events \
            (mouse down, moves, up).",
        args: &[
            SESSION,
            TAB,
            REF,
            X,
            Y,
            arg("to_ref", Ty::Str, false, "The element to release on."),
            arg(
                "to_x",
                Ty::Int(0, 100_000),
                false,
                "Only when ref is a <canvas>: where to release, from its top-left, with to_y.",
            ),
            arg("to_y", Ty::Int(0, 100_000), false, "With to_x."),
        ],
        annotations: ACT,
        one_of: &["to_ref", "to_x"],
        build: |a| {
            let to = match (a.eref("to_ref"), a.offset("to_x", "to_y")?) {
                (Some(r), _) => DragTo::Element(r),
                (None, Some(o)) => DragTo::Offset(o),
                (None, None) => return Err("`to_ref` or `to_x` with `to_y` is required".into()),
            };
            Ok(AgentCall::Drag {
                session: a.session()?,
                tab: a.tab()?,
                target: a.target()?,
                at: a.offset("x", "y")?,
                to,
            })
        },
    },
    Tool {
        name: "scroll",
        description: "Scroll an element by ref into view; or, with a direction, scroll the page \
            (or the scrollable element under ref) by amount pixels, as a mouse wheel does.",
        args: &[
            SESSION,
            TAB,
            arg(
                "ref",
                Ty::Str,
                false,
                "The element to bring into view or scroll inside.",
            ),
            arg(
                "direction",
                Ty::Enum(&["up", "down", "left", "right"]),
                false,
                "Wheel direction.",
            ),
            arg(
                "amount",
                Ty::Int(1, 100_000),
                false,
                "Pixels to scroll (default: most of the viewport).",
            ),
        ],
        annotations: Annotations {
            destructive: false,
            ..ACT
        },
        one_of: &[],
        build: |a| {
            let direction = match a.str("direction").as_deref() {
                Some("up") => Some(Direction::Up),
                Some("down") => Some(Direction::Down),
                Some("left") => Some(Direction::Left),
                Some("right") => Some(Direction::Right),
                _ => None,
            };
            let target = a.eref("ref");
            if target.is_none() && direction.is_none() {
                return Err("`ref` or `direction` is required".into());
            }
            Ok(AgentCall::Scroll {
                session: a.session()?,
                tab: a.tab()?,
                target,
                direction,
                amount: a.int("amount"),
            })
        },
    },
    Tool {
        name: "type",
        description: "Type text into a text field by ref (replacing what it holds). Only for text \
            fields (use select for a native dropdown, upload_file for a file input). With submit, press Enter and wait as \
            navigate does when a page load follows.",
        args: &[
            SESSION,
            TAB,
            REF,
            arg("text", Ty::Str, true, "The text to type."),
            arg("submit", Ty::Bool, false, "Press Enter afterwards."),
        ],
        annotations: ACT,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::Type {
                session: a.session()?,
                tab: a.tab()?,
                target: a.target()?,
                text: a.req("text")?,
                submit: a.bool("submit"),
            })
        },
    },
    Tool {
        name: "select",
        description: "Choose an option of a native <select> dropdown (or of the <select> an \
            <option> ref belongs to) by its visible label or value: exact first, then with \
            Unicode spaces as plain ones, then case-insensitive; of equal options the first, \
            and the answer says so. It sets a single choice, on a <select multiple> too (the \
            others are cleared). Lists the enabled options when none matches. For a custom \
            JS/ARIA dropdown, click it and then its choice (or type into a searchable combobox).",
        args: &[
            SESSION,
            TAB,
            REF,
            arg("option", Ty::Str, true, "The option's label or value."),
        ],
        annotations: ACT,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::Select {
                session: a.session()?,
                tab: a.tab()?,
                target: a.target()?,
                option: a.req("option")?,
            })
        },
    },
    Tool {
        name: "press_key",
        description: "Send a named key (Enter, Escape, ArrowDown, Control+A) to the page. \
            Alt+ArrowLeft, Alt+ArrowRight, F5 and Control+R go back, forward and reload this \
            tab; the browser's other shortcuts (tabs, the address bar) never act for an agent: \
            the key goes to the page only.",
        args: &[
            SESSION,
            TAB,
            arg("key", Ty::Str, true, "Key name with optional modifiers."),
        ],
        annotations: ACT,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::PressKey {
                session: a.session()?,
                tab: a.tab()?,
                key: a.req("key")?,
            })
        },
    },
    Tool {
        name: "screenshot",
        description: "A PNG of what the tab shows, of one element (scrolled into view first) or \
            of the whole page.",
        args: &[
            SESSION,
            TAB,
            arg("ref", Ty::Str, false, "Crop to this element."),
            arg(
                "full_page",
                Ty::Bool,
                false,
                "The whole page, beyond the view.",
            ),
        ],
        annotations: Annotations {
            idempotent: false,
            ..READ_WEB
        },
        one_of: &[],
        build: |a| {
            let full_page = a.bool("full_page");
            let crop = a.eref("ref");
            if full_page && crop.is_some() {
                return Err("`ref` and `full_page` exclude each other".into());
            }
            Ok(AgentCall::Screenshot {
                session: a.session()?,
                tab: a.tab()?,
                crop,
                full_page,
            })
        },
    },
    Tool {
        name: "list_tabs",
        description: "The session's tabs (only those): handle, title, URL and whether it is \
            loading.",
        args: &[SESSION],
        annotations: READ,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::ListTabs {
                session: a.session()?,
            })
        },
    },
    Tool {
        name: "focus_tab",
        description: "Bring a session tab forward: the window shows the Agent space and selects it.",
        args: &[SESSION, TAB],
        annotations: UI,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::FocusTab {
                session: a.session()?,
                tab: a.tab()?,
            })
        },
    },
    Tool {
        name: "open_tab",
        description: "Open a background tab in the browser's Agent space; with a URL (on the \
            session's sites), returns once it has loaded. A tab a session tab's page opens (a \
            pop-up, target=_blank) joins the session too.",
        args: &[
            SESSION,
            arg("url", Ty::Str, false, "http(s) URL; blank when omitted."),
        ],
        annotations: ACT,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::OpenTab {
                session: a.session()?,
                url: a.str("url"),
            })
        },
    },
    Tool {
        name: "close_tab",
        description: "Close a tab of the session.",
        args: &[SESSION, TAB],
        annotations: Annotations {
            open_world: false,
            ..ACT
        },
        one_of: &[],
        build: |a| {
            Ok(AgentCall::CloseTab {
                session: a.session()?,
                tab: a.tab()?,
            })
        },
    },
    Tool {
        name: "wait_for",
        description: "Wait until text appears or is gone, an element exists, the page has \
            loaded, or the address changes (url, navigation; in-page history changes count). \
            Text is matched in what the page shows, not in form fields' values unless in_values. \
            load waits for the document's own load only: a page that fetches after an in-page \
            navigation is not followed, so wait for its text or url instead.",
        args: &[
            SESSION,
            TAB,
            arg("text", Ty::Str, false, "Text to wait for."),
            arg("text_gone", Ty::Str, false, "Text to wait to disappear."),
            arg("ref", Ty::Str, false, "Element ref to wait for."),
            arg(
                "load",
                Ty::Bool,
                false,
                "Wait for the load to finish (true).",
            ),
            arg(
                "url",
                Ty::Str,
                false,
                "Wait until the tab's address contains this.",
            ),
            arg(
                "navigation",
                Ty::Bool,
                false,
                "Wait until the address or the document changes (true).",
            ),
            arg(
                "in_values",
                Ty::Bool,
                false,
                "Also match text in form fields' values.",
            ),
            arg(
                "timeout_ms",
                Ty::Int(1, 120_000),
                false,
                "Give up after this long (default 30000).",
            ),
        ],
        annotations: READ,
        one_of: &["text", "text_gone", "ref", "load", "url", "navigation"],
        build: |a| {
            Ok(AgentCall::WaitFor {
                session: a.session()?,
                tab: a.tab()?,
                condition: if let Some(t) = a.str("text") {
                    WaitCondition::Text(t)
                } else if let Some(t) = a.str("text_gone") {
                    WaitCondition::TextGone(t)
                } else if let Some(r) = a.eref("ref") {
                    WaitCondition::Element(r)
                } else if let Some(u) = a.str("url") {
                    WaitCondition::Url(u)
                } else if a.bool("navigation") {
                    WaitCondition::Navigation
                } else {
                    WaitCondition::Load
                },
                in_values: a.bool("in_values"),
                timeout_ms: a.int("timeout_ms"),
            })
        },
    },
    Tool {
        name: "evaluate",
        description: "Run JavaScript in the page: an expression or statements (the last \
            statement's value is returned; a top-level return or await works). A promise is \
            awaited. Returns JSON; a DOM node or a function is named, not serialised; a throw \
            returns the error with its stack.",
        args: &[
            SESSION,
            TAB,
            arg(
                "script",
                Ty::Str,
                true,
                "JavaScript expression or statements.",
            ),
            arg(
                "timeout_ms",
                Ty::Int(1, 120_000),
                false,
                "Stop the script and stop waiting for its promise after this long (default 30000).",
            ),
        ],
        annotations: ACT,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::Evaluate {
                session: a.session()?,
                tab: a.tab()?,
                script: a.req("script")?,
                timeout_ms: a.int("timeout_ms"),
            })
        },
    },
    Tool {
        name: "fill_secret",
        description: "Fill a login field with the tab's site's saved login from Wubble's password \
            manager: its username, or its password, into the field of a sign-in form the password \
            manager recognised for it. The value never reaches you. The first fill on a site asks \
            the user, who picks the login (blocks until they answer: allow a long tool timeout); \
            allowed, later fills on that site go without asking until the connection closes. \
            Afterwards, while a tab is on that site, only clicks, keys, navigation, screenshots and \
            read_page work there: evaluate, read_text, type, select and wait_for with in_values \
            are refused until the tab leaves the site.",
        args: &[
            SESSION,
            TAB,
            arg(
                "ref",
                Ty::Str,
                true,
                "The field, a ref from read_page (stale after a navigation).",
            ),
            arg(
                "secret",
                Ty::Enum(&SECRETS),
                true,
                "Which part of the saved login.",
            ),
        ],
        annotations: ACT,
        one_of: &[],
        build: |a| {
            Ok(AgentCall::FillSecret {
                session: a.session()?,
                tab: a.tab()?,
                target: a.target()?,
                secret: {
                    let name = a.req("secret")?;
                    Secret::ALL
                        .into_iter()
                        .find(|(n, _)| *n == name)
                        .map(|(_, s)| s)
                        .ok_or_else(|| format!("no secret {name:?}"))?
                },
            })
        },
    },
    Tool {
        name: "upload_file",
        description: "Attach local files to a file input by ref (hidden ones too), firing input \
            and change. One path, or paths for an <input multiple>; absolute paths. For an upload \
            button that is not a file input, read_page for the input it uses.",
        args: &[
            SESSION,
            TAB,
            REF,
            arg(
                "path",
                Ty::Str,
                false,
                "Absolute path to a local file to upload.",
            ),
            arg(
                "paths",
                Ty::StrList,
                false,
                "Absolute paths to local files (for <input multiple>).",
            ),
        ],
        annotations: ACT,
        one_of: &["path", "paths"],
        build: |a| {
            let paths = match a.str("path") {
                Some(p) => vec![p],
                None => a.list("paths"),
            };
            if paths.is_empty() || paths.iter().any(|p| p.trim().is_empty()) {
                return Err("`path` or non-empty `paths` is required".into());
            }
            // a relative path would resolve against the browser's working directory
            if let Some(p) = paths
                .iter()
                .find(|p| !std::path::Path::new(p).is_absolute())
            {
                return Err(format!("{p:?} is not an absolute path"));
            }
            Ok(AgentCall::UploadFile {
                session: a.session()?,
                tab: a.tab()?,
                target: a.target()?,
                paths,
            })
        },
    },
];

pub fn find(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.name == name)
}

impl Ty {
    fn schema(self, doc: &str) -> Value {
        let mut m = match self {
            Ty::Str => json!({"type": "string"}),
            Ty::Int(lo, hi) => json!({"type": "integer", "minimum": lo, "maximum": hi}),
            Ty::Bool => json!({"type": "boolean"}),
            Ty::StrList => json!({"type": "array", "items": {"type": "string"}}),
            Ty::Enum(vs) => json!({"type": "string", "enum": vs}),
        };
        m["description"] = doc.into();
        m
    }

    fn accepts(self, v: &Value) -> bool {
        match self {
            Ty::Str => v.is_string(),
            Ty::Int(lo, hi) => v
                .as_u64()
                .is_some_and(|n| (u64::from(lo)..=u64::from(hi)).contains(&n)),
            Ty::Bool => v.is_boolean(),
            Ty::StrList => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
            Ty::Enum(vs) => v.as_str().is_some_and(|s| vs.contains(&s)),
        }
    }
}

impl Tool {
    pub fn input_schema(&self) -> Value {
        let props: Map<String, Value> = self
            .args
            .iter()
            .map(|a| (a.name.to_string(), a.ty.schema(a.doc)))
            .collect();
        let required: Vec<&str> = self
            .args
            .iter()
            .filter(|a| a.required)
            .map(|a| a.name)
            .collect();
        let mut s = json!({
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false,
        });
        if !self.one_of.is_empty() {
            let alts: Vec<Value> = self
                .one_of
                .iter()
                .map(|n| json!({"required": [n]}))
                .collect();
            s["oneOf"] = alts.into();
        }
        s
    }

    /// The `tools/list` entry.
    pub fn listing(&self) -> Value {
        let a = &self.annotations;
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": self.input_schema(),
            "annotations": {
                "readOnlyHint": a.read_only,
                "destructiveHint": a.destructive,
                "idempotentHint": a.idempotent,
                "openWorldHint": a.open_world,
            },
        })
    }

    /// Checks `args` against the row: unknown names, missing required ones, wrong types, and the
    /// exactly-one groups. The error is the text for an `InvalidParams` reply.
    pub fn validate(&self, args: &Map<String, Value>) -> Result<(), String> {
        if let Some(k) = args
            .keys()
            .find(|k| !self.args.iter().any(|a| a.name == k.as_str()))
        {
            return Err(format!("unknown argument `{k}`"));
        }
        for a in self.args {
            match args.get(a.name) {
                None if a.required => return Err(format!("missing argument `{}`", a.name)),
                Some(v) if !a.ty.accepts(v) => {
                    return Err(format!("argument `{}` has the wrong type or value", a.name));
                }
                _ => {}
            }
        }
        if !self.one_of.is_empty() {
            let n = self
                .one_of
                .iter()
                .filter(|k| args.get(**k).is_some_and(|v| *v != Value::Bool(false)))
                .count();
            if n != 1 {
                return Err(format!(
                    "exactly one of {} is required (a boolean counts only when true)",
                    self.one_of.join(", ")
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_the_v0_set_is_complete() {
        let mut names: Vec<_> = TOOLS.iter().map(|t| t.name).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len());
        for n in [
            "start_session",
            "stop_session",
            "navigate",
            "read_page",
            "click",
            "type",
            "select",
            "press_key",
            "screenshot",
            "list_tabs",
            "open_tab",
            "close_tab",
            "wait_for",
            "evaluate",
            "fill_secret",
            "select",
            "upload_file",
            "request_more",
            "read_text",
            "focus_tab",
            "scroll",
            "hover",
            "drag",
        ] {
            assert!(find(n).is_some(), "{n}");
        }
        assert_eq!(TOOLS.len(), 22);
    }

    #[test]
    fn every_schema_is_well_formed() {
        for t in TOOLS {
            let l = t.listing();
            let s = &l["inputSchema"];
            assert_eq!(s["type"], "object");
            let props = s["properties"].as_object().unwrap();
            for r in s["required"].as_array().unwrap() {
                assert!(props.contains_key(r.as_str().unwrap()), "{}", t.name);
            }
            assert!(l["annotations"]["readOnlyHint"].is_boolean());
        }
    }

    #[test]
    fn validate_cases() {
        let nav = find("navigate").unwrap();
        let ok = json!({"session": "s", "tab": "t", "url": "https://a.test"});
        assert!(nav.validate(ok.as_object().unwrap()).is_ok());
        let both = json!({"session": "s", "tab": "t", "url": "u", "action": "back"});
        assert!(nav.validate(both.as_object().unwrap()).is_err());
        let none = json!({"session": "s", "tab": "t"});
        assert!(nav.validate(none.as_object().unwrap()).is_err());
        let bad = json!({"session": "s", "tab": "t", "action": "sideways"});
        assert!(nav.validate(bad.as_object().unwrap()).is_err());
        let extra = json!({"session": "s", "tab": "t", "url": "u", "x": 1});
        assert!(
            nav.validate(extra.as_object().unwrap())
                .unwrap_err()
                .contains("unknown")
        );
        let neg = json!({"session": "s", "tab": "t", "ref": "e1.2", "count": -1});
        assert!(
            find("click")
                .unwrap()
                .validate(neg.as_object().unwrap())
                .is_err()
        );
    }

    #[test]
    fn select_schema_and_validation() {
        let sel = find("select").unwrap();
        let schema = sel.input_schema();
        let req: Vec<&str> = schema["required"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        assert_eq!(req, ["session", "tab", "ref", "option"]);
        let ok = json!({"session": "s", "tab": "t", "ref": "e1.5", "option": "Canada"});
        assert!(sel.validate(ok.as_object().unwrap()).is_ok());
        for bad in [
            json!({"session": "s", "tab": "t", "ref": "e1.5"}),
            json!({"session": "s", "tab": "t", "option": "Canada"}),
            json!({"session": "s", "tab": "t", "ref": "e1.5", "option": 42}),
            json!({"session": "s", "tab": "t", "ref": "e1.5", "option": "CA", "extra": true}),
        ] {
            assert!(sel.validate(bad.as_object().unwrap()).is_err(), "{bad}");
        }
        let ty = find("type").unwrap();
        assert!(ty.description.contains("select"));
        assert!(ty.description.contains("upload_file"));
    }

    #[test]
    fn upload_file_schema_validation_and_parsing() {
        use crate::call::{ElementRef, SessionId, TabId, parse_named};
        // an absolute path where the tests run
        let abs = |name: &str| {
            if cfg!(windows) {
                format!("C:\\tmp\\{name}")
            } else {
                format!("/tmp/{name}")
            }
        };

        let tool = find("upload_file").unwrap();
        let schema = tool.input_schema();
        assert_eq!(schema["required"], json!(["session", "tab", "ref"]));
        assert_eq!(
            schema["oneOf"],
            json!([{"required": ["path"]}, {"required": ["paths"]}])
        );
        assert_eq!(schema["properties"]["path"]["type"], "string");
        assert_eq!(schema["properties"]["paths"]["type"], "array");
        assert_eq!(schema["properties"]["paths"]["items"]["type"], "string");

        let single = json!({
            "session": "s",
            "tab": "t",
            "ref": "e1.9",
            "path": abs("resume.pdf")
        });
        assert_eq!(
            parse_named("upload_file", single.as_object().unwrap()),
            Some(Ok(AgentCall::UploadFile {
                session: SessionId("s".into()),
                tab: TabId("t".into()),
                target: ElementRef("e1.9".into()),
                paths: vec![abs("resume.pdf")],
            }))
        );

        let multi = json!({
            "session": "s",
            "tab": "t",
            "ref": "e1.9",
            "paths": [abs("a.pdf"), abs("b.pdf")]
        });
        assert_eq!(
            parse_named("upload_file", multi.as_object().unwrap()),
            Some(Ok(AgentCall::UploadFile {
                session: SessionId("s".into()),
                tab: TabId("t".into()),
                target: ElementRef("e1.9".into()),
                paths: vec![abs("a.pdf"), abs("b.pdf")],
            }))
        );

        for bad in [
            json!({"session": "s", "tab": "t", "ref": "e1.9"}),
            json!({"session": "s", "tab": "t", "ref": "e1.9", "path": "/a", "paths": ["/b"]}),
            json!({"session": "s", "tab": "t", "ref": "e1.9", "paths": []}),
            json!({"session": "s", "tab": "t", "ref": "e1.9", "path": ""}),
            json!({"session": "s", "tab": "t", "ref": "e1.9", "paths": ["/a", ""]}),
            json!({"session": "s", "tab": "t", "ref": "e1.9", "paths": [123]}),
            json!({"session": "s", "tab": "t", "path": "/a"}),
            json!({"session": "s", "tab": "t", "ref": "e1.9", "path": "resume.pdf"}),
            json!({"session": "s", "tab": "t", "ref": "e1.9", "path": "./resume.pdf"}),
            json!({"session": "s", "tab": "t", "ref": "e1.9", "paths": [abs("a"), "b/c"]}),
        ] {
            assert!(
                parse_named("upload_file", bad.as_object().unwrap())
                    .unwrap()
                    .is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn fill_secret_takes_a_part_of_the_login() {
        use crate::call::{ElementRef, SessionId, TabId, parse_named};
        let call = |secret: Value| {
            let args = json!({"session": "s", "tab": "t", "ref": "e1.4", "secret": secret});
            parse_named("fill_secret", args.as_object().unwrap()).unwrap()
        };
        let fill = |secret| {
            Ok(AgentCall::FillSecret {
                session: SessionId("s".into()),
                tab: TabId("t".into()),
                target: ElementRef("e1.4".into()),
                secret,
            })
        };
        let cases = [
            ("username", json!("username"), fill(Secret::Username)),
            ("password", json!("password"), fill(Secret::Password)),
        ];
        for (name, secret, want) in cases {
            assert_eq!(call(secret), want, "{name}");
        }
        for (name, bad) in [
            ("a 0.6.6 variable name", json!("GITHUB_TOKEN")),
            ("another case", json!("Password")),
            ("not a string", json!(1)),
        ] {
            assert!(call(bad).is_err(), "{name}");
        }
        for (s, name) in [
            (Secret::Username, "username"),
            (Secret::Password, "password"),
        ] {
            assert_eq!(s.name(), name);
        }
        let schema = find("fill_secret").unwrap().input_schema();
        assert_eq!(
            schema["properties"]["secret"]["enum"],
            json!(["username", "password"])
        );
    }
}
