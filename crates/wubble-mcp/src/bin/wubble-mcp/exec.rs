//! Each tool as DevTools commands. A session's tabs are the only targets a call can name: every
//! handle goes through [`Sessions`], and a tab a session's page opens joins it.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use wubble_mcp::keys::{self, BrowserKey, Chord};
use wubble_mcp::session::{self, Sessions, Tab};
use wubble_mcp::snapshot::{self, READ_CHARS, READ_ITEMS};
use wubble_mcp::{
    AgentCall, ButtonKind, CallId, Direction, DragTo, ElementRef, NavTarget, Offset, Secret,
    SessionId, TabId, ToolResult, WaitCondition, progress,
};

use crate::Out;
use crate::cdp::{APPROVAL, BEAT, Cdp, Refused};

/// How long a call waits for the page unless it says otherwise.
const WAIT: Duration = Duration::from_secs(30);
/// How long an action that may start a navigation (a click, a key) waits for one to begin.
const SETTLE: Duration = Duration::from_millis(300);
/// The same after `type` with `submit`.
const SUBMIT_GRACE: Duration = Duration::from_secs(1);
/// How long a tab the page asked to open may take to appear.
const POPUP: Duration = Duration::from_secs(5);
/// How many times a pointer action looks for its element where it shows, `POLL` apart.
const HIT_TRIES: u32 = 10;
/// How often `wait_for` looks.
const POLL: Duration = Duration::from_millis(100);
/// Steps a drag's pointer moves in between its press and its release.
const DRAG_STEPS: u32 = 8;
/// Characters of a script's value `evaluate` returns.
const EVAL_CHARS: usize = 100_000;
/// The tallest full-page screenshot (CSS px).
const TALLEST: f64 = 16_384.0;
/// The DevTools object group the relay's handles live in (released after each call).
const GROUP: &str = "wubble-mcp";

/// Turns `evaluate`'s value into plain JSON (called on it with `returnByValue`): nodes and
/// functions named, cycles and depth cut, maps and sets as objects and arrays (tag v0.6.6
/// `host/agent.rs`).
const SERIALISE: &str = "function(){const seen=new WeakSet();let n=0;\
const walk=(v,d)=>{if(v===undefined)return null;\
if(typeof v==='bigint'||typeof v==='symbol')return v.toString();\
if(typeof v==='number'&&!isFinite(v))return String(v);\
if(v===null||(typeof v!=='object'&&typeof v!=='function'))return v;\
if(typeof v==='function')return '[function '+(v.name||'anonymous')+']';\
if(typeof Node!=='undefined'&&v instanceof Node)return '[node '+String(v.nodeName).toLowerCase()+(v.id?'#'+v.id:'')+']';\
if(seen.has(v))return '[circular]';if(d>20||++n>20000)return '[cut]';seen.add(v);\
if(v instanceof Date)return isNaN(v)?null:v.toISOString();if(v instanceof RegExp)return String(v);\
if(v instanceof Error)return v.stack||String(v);\
if(v instanceof Map)return Object.fromEntries(Array.from(v,([k,x])=>[String(k),walk(x,d+1)]));\
if(v instanceof Set||Array.isArray(v)||ArrayBuffer.isView(v))return Array.from(v,x=>walk(x,d+1));\
const o={};for(const k of Object.keys(v))o[k]=walk(v[k],d+1);return o};return walk(this,0)}";

/// `type`: focuses a text field and selects what it holds, or says why it is not one.
const FOCUS_FIELD: &str = "function(){const t=this,tag=t.tagName;\
const field=tag==='TEXTAREA'||(tag==='INPUT'&&!/^(button|checkbox|color|file|hidden|image|radio|range|reset|submit)$/i.test(t.type))||t.isContentEditable;\
if(!field)return 'not a text field: <'+String(tag).toLowerCase()+(t.type?' type='+t.type:'')+'> (select for a dropdown, upload_file for a file input)';\
t.focus();try{if(tag==='INPUT'||tag==='TEXTAREA'){t.select();}else{const r=document.createRange();r.selectNodeContents(t);\
const s=getSelection();s.removeAllRanges();s.addRange(r);}}catch(e){}return ''}";
/// `fill_secret`: whether the node is a field the login's part may go into (a password only into
/// an <input type=password>, where a page shows it masked), or why not.
const FILL_FIELD: &str = "function(password){const t=this,ty=String(t.type).toLowerCase();\
if(t.tagName!=='INPUT'||t.readOnly||t.disabled)return 'not an editable <input>: <'+String(t.tagName).toLowerCase()+'>';\
if(password)return ty==='password'?'':'a password goes only into an <input type=password>, not type='+ty;\
return /^(button|checkbox|color|file|hidden|image|radio|range|reset|submit|password)$/.test(ty)?'not a username field: <input type='+ty+'>':''}";
/// What a text field holds.
/// What the browser's refusal of a script says where a login was filled (//wubble/agents.cc
/// kTainted): the relay's own checks then step aside and leave the rule to the browser.
const TAINTED: &str = "a saved login was filled on this site";

const FIELD_VALUE: &str = "function(){return 'value' in this?String(this.value):this.innerText}";
/// `select`: matches an option by label or value, exact, then with Unicode spaces as plain ones,
/// then case-insensitive.
const SELECT: &str = "function(want){const s=this.tagName==='OPTION'?this.closest('select'):this;\
if(!s||s.tagName!=='SELECT')return {error:'not a native <select>: click a custom dropdown, then its choice'};\
const opts=[...s.options].filter(o=>!o.disabled),norm=x=>String(x).replace(/\\s+/gu,' ').trim(),low=x=>norm(x).toLowerCase();\
const tests=[o=>o.label===want||o.value===want,o=>norm(o.label)===norm(want)||norm(o.value)===norm(want),\
o=>low(o.label)===low(want)||low(o.value)===low(want)];\
for(const t of tests){const m=opts.filter(t);if(m.length){for(const o of s.options)o.selected=false;m[0].selected=true;\
s.dispatchEvent(new Event('input',{bubbles:true}));s.dispatchEvent(new Event('change',{bubbles:true}));\
return {chosen:m[0].label,of:m.length}}}\
return {error:'no option '+JSON.stringify(want)+'; the enabled ones: '+opts.map(o=>JSON.stringify(o.label)).join(', ')}}";
/// `upload_file`: whether the node is a file input, and takes several files.
const FILE_INPUT: &str = "function(){return this.tagName==='INPUT'&&this.type==='file'?(this.multiple?'multiple':'one'):''}";
/// An element's text.
const ELEMENT_TEXT: &str = "function(){return this.innerText??this.textContent??''}";
/// `wait_for` text: in what the page shows, and with `in_values` in its fields' values.
const HAS_TEXT: &str = "function(want,values){const b=document.body||document.documentElement;\
if(b&&b.innerText.includes(want))return true;\
return values&&[...document.querySelectorAll('input,textarea,select')].some(f=>String(f.value).includes(want))}";

pub struct Exec {
    socket: Option<PathBuf>,
    cdp: Option<Cdp>,
    sessions: Sessions,
    beats: Beats,
    /// Targets a session tab's page opened, to adopt: (session, target).
    adopt: Vec<(SessionId, String)>,
    /// The agent app's name, for the browser's sheet (`Peer::client`).
    pub client: Option<String>,
}

/// The running call's progress notifications, numbered from its start.
struct Beats {
    out: Arc<Out>,
    call: Option<CallId>,
    step: u64,
}

impl Beats {
    fn beat(&mut self, message: &str) {
        self.step += 1;
        if let Some(p) = self
            .call
            .as_ref()
            .and_then(|id| progress(id, self.step, message))
        {
            self.out.send(&p);
        }
    }
}

/// How a call ends: a result, or an error the agent reads.
type Done = Result<ToolResult, String>;

fn text(s: impl Into<String>) -> Done {
    Ok(ToolResult::text(s))
}

fn s(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

impl Exec {
    pub fn new(socket: Option<PathBuf>, out: Arc<Out>) -> Exec {
        Exec {
            socket,
            cdp: None,
            sessions: Sessions::default(),
            beats: Beats {
                out,
                call: None,
                step: 0,
            },
            adopt: Vec::new(),
            client: None,
        }
    }

    /// Runs one call to its result.
    pub fn run(&mut self, id: &CallId, call: AgentCall) -> ToolResult {
        self.beats.call = Some(id.clone());
        self.beats.step = 0;
        // the page whose handles the call may hold
        let page = (call.session().zip(call.tab()))
            .and_then(|(s, t)| self.sessions.tab(s, t).ok())
            .map(|t| t.cdp.clone());
        let done = self.pump().and_then(|_| self.dispatch(call));
        if self.cdp.as_ref().is_some_and(|c| !c.alive()) {
            self.cdp = None;
            self.sessions.clear();
        }
        if let (Some(cdp), Some(page)) = (self.cdp.as_mut(), page) {
            let group = json!({"objectGroup": GROUP});
            _ = cdp.call(Some(&page), "Runtime.releaseObjectGroup", group);
        }
        done.unwrap_or_else(ToolResult::error)
    }

    /// The connection ends: the sessions' tabs close, as `stop_session` without `keep_tabs`.
    pub fn close(&mut self) {
        let tabs = self.sessions.clear();
        if let Some(cdp) = self.cdp.as_mut() {
            for t in tabs {
                _ = cdp.call(None, "Target.closeTarget", json!({"targetId": t.target}));
            }
        }
    }

    fn beat(&mut self, message: &str) {
        self.beats.beat(message);
    }

    /// `method` on the browser target, for as long as the browser's owner may take to answer
    /// its sheet, with progress (`message`) meanwhile.
    fn waiting(&mut self, method: &str, params: Value, message: &str) -> Result<Value, String> {
        let beats = &mut self.beats;
        let cdp = self
            .cdp
            .as_mut()
            .ok_or("not connected to the browser: start_session again")?;
        let deadline = Instant::now() + APPROVAL;
        cdp.call_until(None, method, params, deadline, &mut || beats.beat(message))
    }

    fn cdp(&mut self) -> Result<&mut Cdp, String> {
        self.cdp
            .as_mut()
            .ok_or_else(|| "not connected to the browser: start_session again".into())
    }

    fn connect(&mut self) -> Result<(), String> {
        if self.cdp.is_some() {
            return Ok(());
        }
        let path = self.socket.clone().ok_or(
            "cannot tell where Wubble's user-data directory is (no HOME or LOCALAPPDATA): pass --profile DIR",
        )?;
        let beats = &mut self.beats;
        let connected = Cdp::connect(&path, self.client.as_deref(), &mut |m| beats.beat(m));
        let mut cdp = connected.map_err(|r| match r {
            Refused::NotHosting => format!(
                "Wubble is not hosting agent sessions: in the running Wubble, turn on Settings > \
                Agents (MCP) > Host Wubble's MCP server (nothing listens at {}; another \
                user-data directory: --profile DIR)",
                path.display()
            ),
            Refused::Foreign(why) => why,
            Refused::Denied => "the browser's owner refused the connection".into(),
            Refused::Failed(why) => why,
        })?;
        cdp.call(None, "Target.setDiscoverTargets", json!({"discover": true}))?;
        self.cdp = Some(cdp);
        Ok(())
    }

    /// Reads the events that came, and adopts the tabs session pages opened.
    fn pump(&mut self) -> Result<Vec<TabId>, String> {
        while let Some(e) = self.next_event(Instant::now() + Duration::from_millis(5))? {
            _ = e;
        }
        let mut adopted = Vec::new();
        for (session, target) in std::mem::take(&mut self.adopt) {
            let tab = self.attach(&target)?;
            adopted.push(self.sessions.add(&session, tab)?);
        }
        Ok(adopted)
    }

    /// The next event by `deadline`, after the registry has seen it.
    fn next_event(&mut self, deadline: Instant) -> Result<Option<Value>, String> {
        let Some(cdp) = self.cdp.as_mut() else {
            return Ok(None);
        };
        let Some(e) = cdp.event(deadline)? else {
            return Ok(None);
        };
        let params = &e["params"];
        match e["method"].as_str() {
            Some("Page.frameNavigated") if params.pointer("/frame/parentId").is_none() => {
                let cdp = s(&e, "sessionId");
                let loader = params["frame"]["loaderId"].as_str().unwrap_or_default();
                self.sessions.committed(&cdp, loader);
            }
            Some("Target.targetDestroyed") => self.sessions.forget(&s(params, "targetId")),
            Some("Target.targetCreated") => {
                let info = &params["targetInfo"];
                let opener = s(info, "openerId");
                if info["type"] == "page"
                    && let Some(session) = self.sessions.owner(&opener)
                {
                    self.adopt.push((session, s(info, "targetId")));
                }
            }
            _ => {}
        }
        Ok(Some(e))
    }

    /// Drives target `target` on a flat session of its own.
    fn attach(&mut self, target: &str) -> Result<Tab, String> {
        let cdp = self.cdp()?;
        let attached = cdp.call(
            None,
            "Target.attachToTarget",
            json!({"targetId": target, "flatten": true}),
        )?;
        let id = s(&attached, "sessionId");
        let on = Some(id.as_str());
        cdp.call(on, "Page.enable", json!({}))?;
        // A background tab's page acts as a focused one: focus, selection and typing work.
        cdp.call(
            on,
            "Emulation.setFocusEmulationEnabled",
            json!({"enabled": true}),
        )?;
        let tree = cdp.call(on, "Page.getFrameTree", json!({}))?;
        Ok(Tab {
            target: target.to_owned(),
            loader: s(&tree["frameTree"]["frame"], "loaderId"),
            cdp: id,
            generation: 1,
        })
    }

    fn tab(&self, session: &SessionId, tab: &TabId) -> Result<Tab, String> {
        self.sessions.tab(session, tab).cloned()
    }

    /// `method` on the tab's page.
    fn on(&mut self, tab: &Tab, method: &str, params: Value) -> Result<Value, String> {
        let id = tab.cdp.clone();
        self.cdp()?.call(Some(&id), method, params)
    }

    fn dispatch(&mut self, call: AgentCall) -> Done {
        match call {
            AgentCall::StartSession {
                sites,
                secrets,
                headless,
                ..
            } => {
                self.connect()?;
                let session = self.sessions.start(sites);
                let tab = self.open(&session, None)?;
                let mut notes = Vec::new();
                if !secrets.is_empty() {
                    notes.push(
                        "secrets need no names: fill_secret asks the user per site, at the first fill there",
                    );
                }
                if headless {
                    notes.push(
                        "headless is ignored: the tabs are background tabs of the user's window",
                    );
                }
                let answer = json!({"session": session.0, "tab": tab.0, "notes": notes});
                text(answer.to_string())
            }
            AgentCall::StopSession { session, keep_tabs } => {
                let tabs = self.sessions.stop(&session)?;
                let cdp = self.cdp()?;
                for t in &tabs {
                    if keep_tabs {
                        _ = cdp.call(None, "Target.detachFromTarget", json!({"sessionId": t.cdp}));
                    } else {
                        _ = cdp.call(None, "Target.closeTarget", json!({"targetId": t.target}));
                    }
                }
                let what = if keep_tabs {
                    "left to the user"
                } else {
                    "closed"
                };
                let noun = if tabs.len() == 1 { "tab" } else { "tabs" };
                text(format!(
                    "Session {} ended; its {} {noun} {what}.",
                    session.0,
                    tabs.len()
                ))
            }
            AgentCall::RequestMore { session, sites, .. } => {
                let new = self.sessions.new_sites(&session, sites)?;
                if !new.is_empty() {
                    let params = json!({"sites": new, "client": self.client});
                    let why = "waiting for the user to allow the sites";
                    self.waiting("Wubble.requestMore", params, why)?;
                    self.sessions.add_sites(&session, new.clone())?;
                }
                let sites = self.sessions.sites(&session)?;
                text(json!({"added": new, "sites": sites}).to_string())
            }
            AgentCall::FillSecret {
                session,
                tab,
                target,
                secret,
            } => {
                let t = self.tab(&session, &tab)?;
                let object = self.object(&t, &target)?;
                let password = json!(secret == Secret::Password);
                // the browser checks the field itself; this names a wrong one sooner (where no
                // login was filled yet: there the browser runs no script)
                let why = match self.call_on(&t, &object, FILL_FIELD, &[password]) {
                    Err(e) if e.contains(TAINTED) => Value::Null,
                    r => r?,
                };
                if let Some(why) = why.as_str().filter(|w| !w.is_empty()) {
                    return Err(why.to_owned());
                }
                let node = self.node(&t, &target)?;
                let (_, url) = self.info(&t)?;
                // before the fill: whatever comes of it, no script reads it back (the browser's
                // rule too, from the command on)
                self.sessions.filled(&url);
                let params = json!({"targetId": t.target, "backendNodeId": node,
                    "secret": secret.name(), "client": self.client});
                self.waiting(
                    "Wubble.fillSecret",
                    params,
                    "waiting for the user to allow the fill",
                )?;
                text(format!(
                    "Filled {} with the {} of the site's saved login.",
                    target.0,
                    secret.name()
                ))
            }
            AgentCall::Navigate {
                session,
                tab,
                target,
            } => {
                let t = self.tab(&session, &tab)?;
                if let NavTarget::Url(url) = &target {
                    session::allowed(self.sessions.sites(&session)?, url)?;
                }
                self.load(&t, &target)
            }
            AgentCall::OpenTab { session, url } => {
                if let Some(u) = &url {
                    session::allowed(self.sessions.sites(&session)?, u)?;
                }
                let tab = self.open(&session, url.as_deref())?;
                let t = self.tab(&session, &tab)?;
                let (title, url) = self.info(&t)?;
                text(json!({"tab": tab.0, "title": title, "url": url}).to_string())
            }
            AgentCall::CloseTab { session, tab } => {
                let t = self.sessions.remove(&session, &tab)?;
                self.cdp()?
                    .call(None, "Target.closeTarget", json!({"targetId": t.target}))?;
                text(format!("Closed {}.", tab.0))
            }
            AgentCall::FocusTab { session, tab } => {
                let t = self.tab(&session, &tab)?;
                self.cdp()?
                    .call(None, "Target.activateTarget", json!({"targetId": t.target}))?;
                text(format!("{} is shown.", tab.0))
            }
            AgentCall::ListTabs { session } => {
                let tabs: Vec<(TabId, Tab)> = self
                    .sessions
                    .tabs(&session)?
                    .into_iter()
                    .map(|(id, t)| (id, t.clone()))
                    .collect();
                let mut list = Vec::new();
                for (id, t) in tabs {
                    let (title, url) = self.info(&t)?;
                    let state = self.eval_value(&t, "document.readyState")?;
                    list.push(json!({
                        "tab": id.0, "title": title, "url": url, "loading": state != "complete",
                    }));
                }
                text(Value::Array(list).to_string())
            }
            AgentCall::ReadPage {
                session,
                tab,
                within,
                max_items,
            } => {
                let t = self.tab(&session, &tab)?;
                let within = within.map(|r| self.node(&t, &r)).transpose()?;
                let tree = self.on(&t, "Accessibility.getFullAXTree", json!({}))?;
                let nodes = tree["nodes"].as_array().cloned().unwrap_or_default();
                let items = snapshot::flatten(&nodes, within)
                    .ok_or("that ref is not in the page's accessibility tree")?;
                let max = max_items.map_or(READ_ITEMS, |n| n as usize);
                let (title, url) = self.info(&t)?;
                let body = snapshot::render(&items, t.generation, max);
                text(format!("{title} <{url}>\n{body}"))
            }
            AgentCall::ReadText {
                session,
                tab,
                within,
                max_chars,
            } => {
                let t = self.tab(&session, &tab)?;
                let all = match within {
                    Some(r) => {
                        let object = self.object(&t, &r)?;
                        self.call_on(&t, &object, ELEMENT_TEXT, &[])?
                    }
                    None => {
                        self.eval_value(&t, "(document.body||document.documentElement).innerText")?
                    }
                };
                let max = max_chars.map_or(READ_CHARS, |n| n as usize);
                text(snapshot::capped(all.as_str().unwrap_or_default(), max))
            }
            AgentCall::Click {
                session,
                tab,
                target,
                at,
                button,
                count,
            } => {
                let t = self.tab(&session, &tab)?;
                let (x, y) = self.point(&t, &target, at)?;
                let button = match button {
                    ButtonKind::Left => "left",
                    ButtonKind::Right => "right",
                    ButtonKind::Middle => "middle",
                };
                self.mouse(&t, "mouseMoved", x, y, json!({}))?;
                for n in 1..=count {
                    let press = json!({"button": button, "clickCount": n});
                    self.mouse(&t, "mousePressed", x, y, press.clone())?;
                    self.mouse(&t, "mouseReleased", x, y, press)?;
                }
                let after = self.settle(&t, SETTLE)?;
                text(format!("Clicked {}.{after}", target.0))
            }
            AgentCall::Hover {
                session,
                tab,
                target,
                at,
            } => {
                let t = self.tab(&session, &tab)?;
                let (x, y) = self.point(&t, &target, at)?;
                self.mouse(&t, "mouseMoved", x, y, json!({}))?;
                text(format!("The pointer is over {}.", target.0))
            }
            AgentCall::Drag {
                session,
                tab,
                target,
                at,
                to,
            } => {
                let t = self.tab(&session, &tab)?;
                let (x0, y0) = self.point(&t, &target, at)?;
                let (x1, y1) = match &to {
                    DragTo::Element(r) => self.point(&t, r, None)?,
                    DragTo::Offset(o) => self.point(&t, &target, Some(*o))?,
                };
                let held = json!({"button": "left", "buttons": 1, "clickCount": 1});
                self.mouse(&t, "mouseMoved", x0, y0, json!({}))?;
                self.mouse(&t, "mousePressed", x0, y0, held.clone())?;
                for i in 1..=DRAG_STEPS {
                    let k = f64::from(i) / f64::from(DRAG_STEPS);
                    let (x, y) = (x0 + (x1 - x0) * k, y0 + (y1 - y0) * k);
                    self.mouse(
                        &t,
                        "mouseMoved",
                        x,
                        y,
                        json!({"button": "left", "buttons": 1}),
                    )?;
                }
                self.mouse(&t, "mouseReleased", x1, y1, held)?;
                let after = self.settle(&t, SETTLE)?;
                text(format!("Dragged {}.{after}", target.0))
            }
            AgentCall::Scroll {
                session,
                tab,
                target,
                direction,
                amount,
            } => {
                let t = self.tab(&session, &tab)?;
                let Some(direction) = direction else {
                    let r = target.ok_or("`ref` or `direction` is required")?;
                    let node = self.node(&t, &r)?;
                    self.on(
                        &t,
                        "DOM.scrollIntoViewIfNeeded",
                        json!({"backendNodeId": node}),
                    )?;
                    return text(format!("{} is in view.", r.0));
                };
                let view =
                    self.on(&t, "Page.getLayoutMetrics", json!({}))?["cssLayoutViewport"].take();
                let (w, h) = (
                    view["clientWidth"].as_f64().unwrap_or(800.0),
                    view["clientHeight"].as_f64().unwrap_or(600.0),
                );
                let (x, y) = match &target {
                    Some(r) => self.point(&t, r, None)?,
                    None => (w / 2.0, h / 2.0),
                };
                let by = |side: f64| amount.map_or(side * 0.8, f64::from);
                let (dx, dy) = match direction {
                    Direction::Up => (0.0, -by(h)),
                    Direction::Down => (0.0, by(h)),
                    Direction::Left => (-by(w), 0.0),
                    Direction::Right => (by(w), 0.0),
                };
                let where_ = "[scrollX, scrollY]";
                let before = self.eval_value(&t, where_)?;
                self.mouse(&t, "mouseWheel", x, y, json!({"deltaX": dx, "deltaY": dy}))?;
                std::thread::sleep(SETTLE);
                let now = self.eval_value(&t, where_)?;
                text(format!("Scrolled: the page was at {before}, is at {now}."))
            }
            AgentCall::Type {
                session,
                tab,
                target,
                text: typed,
                submit,
            } => {
                let t = self.tab(&session, &tab)?;
                let object = self.object(&t, &target)?;
                let why = self.call_on(&t, &object, FOCUS_FIELD, &[])?;
                if why.as_str().is_some_and(|w| !w.is_empty()) {
                    return Err(why.as_str().unwrap_or_default().to_owned());
                }
                if typed.is_empty() {
                    self.key(&t, &keys::parse("Delete")?)?;
                } else {
                    self.on(&t, "Input.insertText", json!({"text": typed}))?;
                }
                let holds = self.call_on(&t, &object, FIELD_VALUE, &[])?;
                let mut answer = format!("{} holds {holds}.", target.0);
                if submit {
                    self.key(&t, &keys::parse("Enter")?)?;
                    answer += &self.settle(&t, SUBMIT_GRACE)?;
                }
                text(answer)
            }
            AgentCall::Select {
                session,
                tab,
                target,
                option,
            } => {
                let t = self.tab(&session, &tab)?;
                let object = self.object(&t, &target)?;
                let r = self.call_on(&t, &object, SELECT, &[json!(option)])?;
                if let Some(e) = r["error"].as_str() {
                    return Err(e.to_owned());
                }
                let of = r["of"].as_u64().unwrap_or(1);
                let note = if of > 1 {
                    format!(" (the first of {of} equal options)")
                } else {
                    String::new()
                };
                text(format!("Chose {}{note}.", r["chosen"]))
            }
            AgentCall::PressKey { session, tab, key } => {
                let t = self.tab(&session, &tab)?;
                let chord = keys::parse(&key)?;
                if let Some(nav) = chord.browser() {
                    let target = match nav {
                        BrowserKey::Back => NavTarget::Back,
                        BrowserKey::Forward => NavTarget::Forward,
                        BrowserKey::Reload => NavTarget::Reload,
                    };
                    return self.load(&t, &target);
                }
                self.key(&t, &chord)?;
                let after = self.settle(&t, SETTLE)?;
                text(format!("Pressed {key}.{after}"))
            }
            AgentCall::Screenshot {
                session,
                tab,
                crop,
                full_page,
            } => {
                let t = self.tab(&session, &tab)?;
                let mut params = json!({"format": "png"});
                if let Some(r) = crop {
                    let node = self.node(&t, &r)?;
                    self.on(
                        &t,
                        "DOM.scrollIntoViewIfNeeded",
                        json!({"backendNodeId": node}),
                    )?;
                    let model = self.on(&t, "DOM.getBoxModel", json!({"backendNodeId": node}))?;
                    let q: Vec<f64> = model["model"]["border"]
                        .as_array()
                        .map(|a| a.iter().filter_map(Value::as_f64).collect())
                        .unwrap_or_default();
                    if q.len() < 8 {
                        return Err(format!("{} has no box to crop to", r.0));
                    }
                    let xs = [q[0], q[2], q[4], q[6]];
                    let ys = [q[1], q[3], q[5], q[7]];
                    let (x, y) = (
                        xs.iter().copied().fold(f64::MAX, f64::min),
                        ys.iter().copied().fold(f64::MAX, f64::min),
                    );
                    let (x1, y1) = (
                        xs.iter().copied().fold(f64::MIN, f64::max),
                        ys.iter().copied().fold(f64::MIN, f64::max),
                    );
                    let view =
                        self.on(&t, "Page.getLayoutMetrics", json!({}))?["cssLayoutViewport"]
                            .take();
                    let (px, py) = (
                        view["pageX"].as_f64().unwrap_or(0.0),
                        view["pageY"].as_f64().unwrap_or(0.0),
                    );
                    params["clip"] = json!({"x": x + px, "y": y + py, "width": x1 - x, "height": y1 - y, "scale": 1});
                    params["captureBeyondViewport"] = json!(true);
                } else if full_page {
                    let size =
                        self.on(&t, "Page.getLayoutMetrics", json!({}))?["cssContentSize"].take();
                    let (w, h) = (
                        size["width"].as_f64().unwrap_or(0.0),
                        size["height"].as_f64().unwrap_or(0.0),
                    );
                    params["clip"] =
                        json!({"x": 0, "y": 0, "width": w, "height": h.min(TALLEST), "scale": 1});
                    params["captureBeyondViewport"] = json!(true);
                }
                let shot = self.on(&t, "Page.captureScreenshot", params)?;
                Ok(ToolResult::image(s(&shot, "data"), "image/png"))
            }
            AgentCall::WaitFor {
                session,
                tab,
                condition,
                in_values,
                timeout_ms,
            } => {
                let limit = timeout_ms.map_or(WAIT, |ms| Duration::from_millis(u64::from(ms)));
                let start = self.tab(&session, &tab)?;
                let (_, start_url) = self.info(&start)?;
                if in_values {
                    self.sessions.scripts(&start_url)?;
                }
                let deadline = Instant::now() + limit;
                let mut beat = Instant::now() + BEAT;
                loop {
                    let t = self.tab(&session, &tab)?;
                    if self.holds(&t, &start, &start_url, &condition, in_values)? {
                        return text("Done.");
                    }
                    if Instant::now() >= deadline {
                        return Err(format!("not yet after {} ms", limit.as_millis()));
                    }
                    if Instant::now() >= beat {
                        beat += BEAT;
                        self.beat("waiting");
                    }
                    let until = Instant::now() + POLL;
                    while self.next_event(until)?.is_some() {}
                }
            }
            AgentCall::Evaluate {
                session,
                tab,
                script,
                timeout_ms,
            } => {
                let t = self.tab(&session, &tab)?;
                let (_, url) = self.info(&t)?;
                self.sessions.scripts(&url)?;
                let limit = timeout_ms.map_or(WAIT, |ms| Duration::from_millis(u64::from(ms)));
                let value = self.evaluate(&t, &script, limit)?;
                text(snapshot::capped(&value, EVAL_CHARS))
            }
            AgentCall::UploadFile {
                session,
                tab,
                target,
                paths,
            } => {
                let t = self.tab(&session, &tab)?;
                if let Some(p) = paths.iter().find(|p| !std::path::Path::new(p).is_file()) {
                    return Err(format!("{p} is not a file"));
                }
                let object = self.object(&t, &target)?;
                let kind = self.call_on(&t, &object, FILE_INPUT, &[])?;
                match kind.as_str() {
                    Some("") | None => return Err(format!("{} is not a file input", target.0)),
                    Some("one") if paths.len() > 1 => {
                        return Err(format!("{} takes one file", target.0));
                    }
                    _ => {}
                }
                let node = self.node(&t, &target)?;
                self.on(
                    &t,
                    "DOM.setFileInputFiles",
                    json!({"files": paths, "backendNodeId": node}),
                )?;
                text(format!("{} holds {} file(s).", target.0, paths.len()))
            }
        }
    }

    /// A new background tab of `session` (in the browser's Agent space), loaded with `url`.
    fn open(&mut self, session: &SessionId, url: Option<&str>) -> Result<TabId, String> {
        let made = self.cdp()?.call(
            None,
            "Target.createTarget",
            json!({"url": "about:blank", "background": true}),
        )?;
        let tab = self.attach(&s(&made, "targetId"))?;
        let id = self.sessions.add(session, tab.clone())?;
        if let Some(u) = url {
            self.load(&tab, &NavTarget::Url(u.to_owned()))?;
        }
        Ok(id)
    }

    fn info(&mut self, tab: &Tab) -> Result<(String, String), String> {
        let info = self.cdp()?.call(
            None,
            "Target.getTargetInfo",
            json!({"targetId": tab.target}),
        )?;
        Ok((
            s(&info["targetInfo"], "title"),
            s(&info["targetInfo"], "url"),
        ))
    }

    /// Navigates and waits for the new page's load.
    fn load(&mut self, tab: &Tab, target: &NavTarget) -> Done {
        let loader = match target {
            NavTarget::Url(url) => {
                let r = self.on(tab, "Page.navigate", json!({"url": url}))?;
                if let Some(e) = r["errorText"].as_str().filter(|e| !e.is_empty()) {
                    return Err(format!("{url}: {e}"));
                }
                // none: a move within the document, done
                let Some(loader) = r["loaderId"].as_str().map(str::to_owned) else {
                    return self.loaded(tab, true);
                };
                Some(loader)
            }
            NavTarget::Back | NavTarget::Forward => {
                let history = self.on(tab, "Page.getNavigationHistory", json!({}))?;
                let step = if *target == NavTarget::Back { -1 } else { 1 };
                let at = history["currentIndex"].as_i64().unwrap_or(0) + step;
                let entry = usize::try_from(at)
                    .ok()
                    .and_then(|i| history["entries"].get(i))
                    .ok_or("no page to go to in that direction")?;
                self.on(
                    tab,
                    "Page.navigateToHistoryEntry",
                    json!({"entryId": entry["id"]}),
                )?;
                None
            }
            NavTarget::Reload => {
                self.on(tab, "Page.reload", json!({}))?;
                None
            }
        };
        let done = self.wait_load(tab, loader.as_deref(), Instant::now() + WAIT)?;
        self.loaded(tab, done)
    }

    fn loaded(&mut self, tab: &Tab, done: bool) -> Done {
        let (title, url) = self.info(tab)?;
        let state = if done {
            "Loaded"
        } else {
            "Still loading after 30 s:"
        };
        text(format!("{state} {url} ({title})."))
    }

    /// Waits for the main frame to commit a document (`loader`'s, when known) and load it, or
    /// to move within its document; false at `deadline`.
    fn wait_load(
        &mut self,
        tab: &Tab,
        loader: Option<&str>,
        deadline: Instant,
    ) -> Result<bool, String> {
        let mut committed = false;
        while let Some(e) = self.next_event(deadline)? {
            if s(&e, "sessionId") != tab.cdp {
                continue;
            }
            let params = &e["params"];
            match e["method"].as_str() {
                Some("Page.frameNavigated")
                    if params.pointer("/frame/parentId").is_none()
                        && loader.is_none_or(|l| params["frame"]["loaderId"] == l) =>
                {
                    // a page from the back-forward cache comes back loaded: no load event
                    committed = true;
                    // where the browser runs no script (TAINTED), the load event tells
                    match self.eval_value(tab, "document.readyState") {
                        Ok(state) if state == "complete" => return Ok(true),
                        Err(e) if !e.contains(TAINTED) => return Err(e),
                        _ => {}
                    }
                }
                Some("Page.navigatedWithinDocument")
                    if loader.is_none() && params["frameId"] == tab.target.as_str() =>
                {
                    return Ok(true);
                }
                Some("Page.loadEventFired") if committed => return Ok(true),
                _ => {}
            }
        }
        Ok(false)
    }

    /// After an action: when the page began a navigation within `grace`, waits for its load.
    fn settle(&mut self, tab: &Tab, grace: Duration) -> Result<String, String> {
        let deadline = Instant::now() + grace;
        while let Some(e) = self.next_event(deadline)? {
            // a tab the page opens joins the session now, so the answer can name it
            if e["method"] == "Page.windowOpen" && s(&e, "sessionId") == tab.cdp {
                let until = Instant::now() + POPUP;
                while self.adopt.is_empty() && self.next_event(until)?.is_some() {}
                let opened: Vec<String> = self.pump()?.into_iter().map(|t| t.0).collect();
                return Ok(match opened.is_empty() {
                    true => " The page asked for a new tab; none opened.".into(),
                    false => format!(" It opened {}.", opened.join(", ")),
                });
            }
            let main = e["params"]["frameId"] == tab.target.as_str();
            let began = matches!(
                e["method"].as_str(),
                Some(
                    "Page.frameStartedLoading"
                        | "Page.frameRequestedNavigation"
                        | "Page.navigatedWithinDocument"
                )
            );
            if s(&e, "sessionId") == tab.cdp && main && began {
                let done = self.wait_load(tab, None, Instant::now() + WAIT)?;
                let (_, url) = self.info(tab)?;
                let state = if done { "loaded" } else { "is still loading" };
                return Ok(format!(
                    " The tab {state} {url}: read_page again for new refs."
                ));
            }
        }
        Ok(String::new())
    }

    /// The DOM node of a ref of the tab's current document.
    fn node(&self, tab: &Tab, r: &ElementRef) -> Result<i64, String> {
        let (generation, node) = snapshot::parse_ref(&r.0)
            .ok_or_else(|| format!("{:?} is not a ref from read_page", r.0))?;
        if generation != tab.generation {
            return Err(format!(
                "{} is stale: the page changed since read_page; read it again",
                r.0
            ));
        }
        Ok(node)
    }

    /// A handle to the ref's node in the page.
    fn object(&mut self, tab: &Tab, r: &ElementRef) -> Result<String, String> {
        let node = self.node(tab, r)?;
        let resolved = self
            .on(
                tab,
                "DOM.resolveNode",
                json!({"backendNodeId": node, "objectGroup": GROUP}),
            )
            .map_err(|_| format!("{} is gone from the page: read_page again", r.0))?;
        Ok(s(&resolved["object"], "objectId"))
    }

    /// `function` called on the object with `args`, its value returned.
    fn call_on(
        &mut self,
        tab: &Tab,
        object: &str,
        function: &str,
        args: &[Value],
    ) -> Result<Value, String> {
        let args: Vec<Value> = args.iter().map(|a| json!({"value": a})).collect();
        let mut r = self.on(
            tab,
            "Runtime.callFunctionOn",
            json!({"objectId": object, "functionDeclaration": function, "arguments": args,
                   "returnByValue": true, "awaitPromise": true}),
        )?;
        thrown(&r)?;
        Ok(r["result"]["value"].take())
    }

    /// An expression's value in the page.
    fn eval_value(&mut self, tab: &Tab, expression: &str) -> Result<Value, String> {
        let mut r = self.on(
            tab,
            "Runtime.evaluate",
            json!({"expression": expression, "returnByValue": true}),
        )?;
        thrown(&r)?;
        Ok(r["result"]["value"].take())
    }

    /// `evaluate`: the script as the console runs it (top-level await; a top-level return runs
    /// it as an async function's body), its value as JSON.
    fn evaluate(&mut self, tab: &Tab, script: &str, limit: Duration) -> Result<String, String> {
        let ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX);
        // the console's mode (top-level await, declarations again); a top-level return does not
        // compile there: the script is then an async function's body
        let run = |expression: &str, repl: bool| {
            json!({"expression": expression, "replMode": repl, "awaitPromise": true,
                   "userGesture": true, "objectGroup": GROUP, "timeout": ms})
        };
        let mut r = self.on(tab, "Runtime.evaluate", run(script, true))?;
        if thrown(&r).is_err_and(|e| e.contains("Illegal return statement")) {
            let body = format!("(async () => {{\n{script}\n}})()");
            r = self.on(tab, "Runtime.evaluate", run(&body, false))?;
        }
        thrown(&r)?;
        let result = &r["result"];
        let value = match result["objectId"].as_str() {
            Some(object) => self.call_on(tab, object, SERIALISE, &[])?,
            None if result.get("unserializableValue").is_some() => {
                result["unserializableValue"].clone()
            }
            None => result.get("value").cloned().unwrap_or(Value::Null),
        };
        Ok(value.to_string())
    }

    /// Whether `wait_for`'s condition holds in the tab now.
    fn holds(
        &mut self,
        tab: &Tab,
        start: &Tab,
        start_url: &str,
        condition: &WaitCondition,
        in_values: bool,
    ) -> Result<bool, String> {
        let has = |me: &mut Self, want: &str| -> Result<bool, String> {
            let document = me.eval_object(tab, "document")?;
            Ok(me.call_on(tab, &document, HAS_TEXT, &[json!(want), json!(in_values)])? == true)
        };
        match condition {
            WaitCondition::Text(t) => has(self, t),
            WaitCondition::TextGone(t) => Ok(!has(self, t)?),
            WaitCondition::Element(r) => Ok(self.object(tab, r).is_ok()),
            WaitCondition::Load => Ok(self.eval_value(tab, "document.readyState")? == "complete"),
            WaitCondition::Url(u) => Ok(self.info(tab)?.1.contains(u.as_str())),
            WaitCondition::Navigation => {
                Ok(tab.generation != start.generation || self.info(tab)?.1 != start_url)
            }
        }
    }

    /// A handle to an expression's object.
    fn eval_object(&mut self, tab: &Tab, expression: &str) -> Result<String, String> {
        let r = self.on(
            tab,
            "Runtime.evaluate",
            json!({"expression": expression, "objectGroup": GROUP}),
        )?;
        thrown(&r)?;
        Ok(s(&r["result"], "objectId"))
    }

    /// The point a pointer acts at: the centre of the ref's box (scrolled into view), or an
    /// offset from its top-left.
    fn point(
        &mut self,
        tab: &Tab,
        r: &ElementRef,
        at: Option<Offset>,
    ) -> Result<(f64, f64), String> {
        let node = self.node(tab, r)?;
        self.on(
            tab,
            "DOM.scrollIntoViewIfNeeded",
            json!({"backendNodeId": node}),
        )
        .map_err(|_| format!("{} is gone from the page: read_page again", r.0))?;
        // the page may still be settling (a scroll, a layout): the point is taken once the
        // element is what the page hit-tests there
        for _ in 0..HIT_TRIES {
            let quads = self.on(tab, "DOM.getContentQuads", json!({"backendNodeId": node}))?;
            let q: Vec<f64> = quads["quads"][0]
                .as_array()
                .map(|a| a.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_default();
            if q.len() < 8 {
                return Err(format!("{} is not shown (it has no box)", r.0));
            }
            let (x, y) = match at {
                Some(o) => (q[0] + f64::from(o.x), q[1] + f64::from(o.y)),
                None => (
                    (q[0] + q[2] + q[4] + q[6]) / 4.0,
                    (q[1] + q[3] + q[5] + q[7]) / 4.0,
                ),
            };
            if self.lands(tab, node, x, y)? {
                return Ok((x, y));
            }
            std::thread::sleep(POLL);
        }
        Err(format!(
            "{} is covered by another element where it shows (a dialog, a banner): deal with \
            that first, or read_page again",
            r.0
        ))
    }

    /// Whether the page hit-tests the point to the node or inside it.
    fn lands(&mut self, tab: &Tab, node: i64, x: f64, y: f64) -> Result<bool, String> {
        #[allow(clippy::cast_possible_truncation)]
        let at = json!({"x": x as i64, "y": y as i64, "includeUserAgentShadowDOM": false});
        let Ok(hit) = self.on(tab, "DOM.getNodeForLocation", at) else {
            return Ok(false);
        };
        let hit = hit["backendNodeId"].as_i64().unwrap_or_default();
        if hit == node {
            return Ok(true);
        }
        let objects = [node, hit].map(|n| json!({"backendNodeId": n, "objectGroup": GROUP}));
        let [target, hit] = objects.map(|o| self.on(tab, "DOM.resolveNode", o));
        let (Ok(target), Ok(hit)) = (target, hit) else {
            return Ok(false);
        };
        let r = self.on(
            tab,
            "Runtime.callFunctionOn",
            json!({"objectId": target["object"]["objectId"],
                   "functionDeclaration": "function(h){return this.contains(h)}",
                   "arguments": [{"objectId": hit["object"]["objectId"]}], "returnByValue": true}),
        );
        match r {
            Ok(r) => Ok(r["result"]["value"] == true),
            // where the browser runs no script (TAINTED) the point is taken unchecked
            Err(e) if e.contains(TAINTED) => Ok(true),
            Err(e) => Err(e),
        }
    }

    fn mouse(
        &mut self,
        tab: &Tab,
        kind: &str,
        x: f64,
        y: f64,
        mut rest: Value,
    ) -> Result<(), String> {
        rest["type"] = json!(kind);
        rest["x"] = json!(x);
        rest["y"] = json!(y);
        self.on(tab, "Input.dispatchMouseEvent", rest).map(drop)
    }

    /// The chord's key down and up, without a native key code: the page has it, the browser's
    /// shortcuts never do.
    fn key(&mut self, tab: &Tab, chord: &Chord) -> Result<(), String> {
        let kind = if chord.text.is_empty() {
            "rawKeyDown"
        } else {
            "keyDown"
        };
        let key = json!({"modifiers": chord.modifiers, "key": chord.key, "code": chord.code,
                         "windowsVirtualKeyCode": chord.key_code});
        let mut down = key.clone();
        down["type"] = json!(kind);
        down["text"] = json!(chord.text);
        down["unmodifiedText"] = json!(chord.text);
        self.on(tab, "Input.dispatchKeyEvent", down)?;
        let mut up = key;
        up["type"] = json!("keyUp");
        self.on(tab, "Input.dispatchKeyEvent", up).map(drop)
    }
}

/// A script's exception as an error.
fn thrown(r: &Value) -> Result<(), String> {
    let Some(e) = r.get("exceptionDetails") else {
        return Ok(());
    };
    let described = e.pointer("/exception/description").and_then(Value::as_str);
    Err(described.map_or_else(|| s(e, "text"), str::to_owned))
}
