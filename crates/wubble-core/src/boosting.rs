//! Boosts and SponsorBlock in the store: the Boost editor (one per window, over the page of one of its tabs,
//! `Surface::Boost`), the page scripts every document starts with, the site menu's Boost rows, and SponsorBlock's
//! lookups, jumps and the skip's toast (`notices::toast`, with Undo). The pure rules are `boost.rs` and `sponsor.rs`; here is
//! what the store keeps of them and when it asks the host for what ([`Effect`]s).
//!
//! Ported from wubble 0.6.6 (tag v0.6.6, `crates/wubble/src/host/boost.rs`: the editor, its preview, zap, Done,
//! Delete, Close, the site menu's rows; `crates/wubble/src/host/videos.rs`: SponsorBlock per tab, the jump table the
//! page is given, undo), the owner's own. There the host kept it; here the store does, and the host runs the effects.
//!
//! Every transition is an arm of [`apply`] (the actions) or a step of [`follow`] (what the store keeps in line after
//! any action: editors whose page went, the page scripts, each tab's SponsorBlock, each window's site rows).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::action::{Action, Effect};
use crate::boost::{self, At, Boost, Pattern, Tint};
use crate::notices::{self, ToastButton};
use crate::pagetheme::PageTheme;
use crate::reduce::step;
use crate::sponsor::{self, Plan, Segment, Skips};
use crate::state::{Holder, Saved, State, TabId, WindowId};
use crate::surface::{Phase, Surface, SurfaceEvent};
use crate::url::{host_of, is_web};
use crate::video::PageCmd;

/// The Boost being edited in a window, on the page of `tab`. Its CSS shows on the page as it is typed
/// (`Effect::BoostCss`); its script on Done (the page reloads).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Editor {
    pub tab: TabId,
    pub draft: Boost,
    /// The element picker runs on the page (`Effect::Zap`).
    pub zapping: bool,
    /// The draft's site is a pattern (`boost::Pattern::parse`): Done stores only one that is.
    pub site_ok: bool,
}

impl Editor {
    fn new(tab: TabId, draft: Boost) -> Editor {
        let site_ok = Pattern::parse(&draft.site).is_some();
        Editor {
            tab,
            draft,
            zapping: false,
            site_ok,
        }
    }
}

/// A change in the editor (boost-panel.tsx's intents). Text fields as typed; `Tint(None)` is no tint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Edit {
    Name(String),
    Site(String),
    Css(String),
    Js(String),
    Font(String),
    Runs(At),
    Tint(Option<Tint>),
    /// The draft on or off.
    Enabled,
    /// The element picker on or off.
    Zap,
    /// Store the draft (only with a site pattern); the page reloads.
    Done,
    /// Forget the Boost; the page reloads.
    Delete,
    /// Leave without storing: the page shows the stored Boosts again.
    Close,
}

/// What a window's site menu and Boost button show: the Boosts of the page its shown tab has (on or off, the editor's
/// order), and whether that page can have one (a web page).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SiteRows {
    pub boosts: Vec<i64>,
    pub boostable: bool,
    /// The page's theme (`pagetools::theme_of`), when it is a web page (the site menu's theme rows).
    #[serde(default)]
    pub theme: Option<PageTheme>,
}

/// What SponsorBlock has of a tab's video: asked, the segments, or no answer (asked again only for another video).
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Lookup {
    #[default]
    Asked,
    Found(Vec<Segment>),
    Failed,
}

/// A jump the page carries out (`kit.js` `jumps`): its id, from, to (seconds).
pub type JumpRow = (usize, f64, f64);

/// A segment on the video controls' seek bar: from, to (seconds) and its colour (`#rrggbb`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkRow {
    pub from: f64,
    pub to: f64,
    pub colour: String,
}

/// SponsorBlock for the YouTube video a tab shows, while the setting is on.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SponsorTab {
    /// The video id (`sponsor::video_id`).
    pub video: String,
    /// The seek bar's segments.
    pub marks: Vec<MarkRow>,
    #[serde(skip)]
    pub lookup: Lookup,
    #[serde(skip)]
    pub plan: Plan,
    #[serde(skip)]
    pub skips: Skips,
    /// The jumps last given to the page, and the document given them (`VideoState::doc`; 0 before the first
    /// snapshot): a new document starts without them.
    #[serde(skip)]
    pub sent: (f64, Vec<JumpRow>),
}

/// The actions of Boosts and SponsorBlock. `None` is a rejected action (it changed nothing).
pub(crate) fn apply(state: &mut State, action: Action, fx: &mut Vec<Effect>) -> Option<()> {
    match action {
        Action::NewBoost { window } => {
            let tab = shown_tab(state, window)?;
            let url = &state.session.tabs.get(&tab)?.page.url;
            let host = host_of(url).filter(|_| is_web(url))?;
            open_editor(state, window, tab, Boost::for_host(&host), fx);
        }
        Action::EditBoost { window, id } => {
            let tab = shown_tab(state, window)?;
            let found = state.saved.boosts.iter().find(|b| b.id == id)?.clone();
            open_editor(state, window, tab, found, fx);
        }
        Action::ToggleBoost { window, id } => {
            let b = state.saved.boosts.iter_mut().find(|b| b.id == id)?;
            b.enabled = !b.enabled;
            if let Some(tab) = shown_tab(state, window) {
                fx.push(Effect::Reload { tab });
            }
        }
        Action::BoostEdit { window, edit } => edit_boost(state, window, edit, fx)?,
        Action::BoostZapped { tab, selector } => {
            let (&window, editor) = state
                .session
                .editors
                .iter_mut()
                .find(|(_, e)| e.tab == tab && e.zapping)?;
            editor.zapping = false;
            // The page answers whatever it likes: only a plain selector becomes a rule.
            if let Some(rule) = selector.as_deref().and_then(boost::zap_rule) {
                let css = &mut editor.draft.css;
                if !css.is_empty() && !css.ends_with('\n') {
                    css.push('\n');
                }
                css.push_str(&rule);
                preview(state, window, fx);
            }
        }
        Action::SetBoosting { on } => state.saved.boosting = on,
        Action::SetSponsor { on } => state.saved.sponsor.enabled = on,
        Action::SponsorFound { tab, video, body } => {
            let entry = state.session.sponsor.get_mut(&tab)?;
            if entry.video != video || entry.lookup != Lookup::Asked {
                return None;
            }
            entry.lookup = match body {
                Some(body) => Lookup::Found(sponsor::parse(&body, &video)),
                None => Lookup::Failed,
            };
            replan(state, tab, fx);
        }
        Action::SponsorSkipped { tab, jump, now } => {
            let entry = state.session.sponsor.get_mut(&tab)?;
            let text = entry.skips.fired(&entry.plan, jump, now)?.text();
            let window = state.session.tabs.get(&tab)?.window;
            // Told in the window's toast only over the tab the window shows; skipping goes on regardless.
            if shown_tab(state, window) == Some(tab) {
                let undo = ToastButton {
                    label: "Undo".into(),
                    then: Box::new(Action::SponsorUndo { tab, now }),
                };
                notices::toast(state, window, text, Some(undo), false, now, fx);
            }
        }
        Action::SponsorUndo { tab, now } => {
            let entry = state.session.sponsor.get_mut(&tab)?;
            let from = entry.skips.undo(now)?;
            // The page loses the jump before it goes back into the segment, or it would skip it again.
            replan(state, tab, fx);
            fx.push(Effect::PlayerCommand {
                tab,
                cmd: PageCmd::Seek(from),
            });
        }
        _ => return None,
    }
    Some(())
}

/// What the store keeps in line after every action, `before` being the saved document before it.
pub(crate) fn follow(state: &mut State, before: &Saved, fx: &mut Vec<Effect>) {
    // An editor outlives neither its tab, nor the window showing another one, nor its surface closing however it
    // closed (its draft goes).
    let opening = |window: &WindowId, surface: Surface| {
        let phase = state
            .session
            .surfaces
            .get(window)
            .and_then(|s| s.get(&surface));
        matches!(phase, Some(Phase::Opening | Phase::Open))
    };
    let gone: Vec<WindowId> = state
        .session
        .editors
        .iter()
        .filter(|(w, e)| shown_tab(state, **w) != Some(e.tab) || !opening(w, Surface::Boost))
        .map(|(w, _)| *w)
        .collect();
    for window in gone {
        close_editor(state, window, fx);
    }
    // The page scripts follow the table; a store that never had a Boost gives none.
    let saved = &state.saved;
    let changed = saved.boosts != before.boosts || saved.boosting != before.boosting;
    if changed || (!state.session.scripted && !saved.boosts.is_empty()) {
        state.session.scripted = true;
        let scripts = boost::page_scripts(if saved.boosting { &saved.boosts } else { &[] });
        fx.push(Effect::PageScripts { scripts });
    }
    follow_sponsor(state, fx);
    // Each window has the Boosts of the page it shows: its site menu lists them, its address field's Boost button
    // shows whether one is on.
    let site = state
        .session
        .windows
        .keys()
        .map(|w| (*w, site_rows(state, *w)))
        .collect();
    state.session.site = site;
}

/// The tab whose page `window` shows: its space's selected row's.
pub(crate) fn shown_tab(state: &State, window: WindowId) -> Option<TabId> {
    let space = state.session.windows.get(&window)?;
    let row = state.saved.space(*space)?.active?;
    let tab = state.session.tab_of(Holder::Row(row))?;
    (state.session.tabs.get(&tab)?.window == window).then_some(tab)
}

fn site_rows(state: &State, window: WindowId) -> SiteRows {
    let url = shown_tab(state, window)
        .and_then(|t| state.session.tabs.get(&t))
        .map_or("", |t| t.page.url.as_str());
    let mut mine: Vec<&Boost> = state
        .saved
        .boosts
        .iter()
        .filter(|b| Pattern::parse(&b.site).is_some_and(|p| p.matches(url)))
        .collect();
    mine.sort_by(|a, b| boost::by_order(a, b));
    let site = is_web(url) && host_of(url).is_some();
    SiteRows {
        boosts: mine.iter().map(|b| b.id).collect(),
        boostable: site,
        theme: site.then(|| crate::pagetools::theme_of(state, url)),
    }
}

/// The editor opens in `window` over `tab` with `draft`; one already there goes first.
fn open_editor(
    state: &mut State,
    window: WindowId,
    tab: TabId,
    draft: Boost,
    fx: &mut Vec<Effect>,
) {
    if state.session.editors.contains_key(&window) {
        close_editor(state, window, fx);
    }
    state
        .session
        .editors
        .insert(window, Editor::new(tab, draft));
    step(state, window, Surface::Boost, SurfaceEvent::Open, fx);
}

/// The editor of `window` closes: its picker stops and the page shows the stored Boosts again.
fn close_editor(state: &mut State, window: WindowId, fx: &mut Vec<Effect>) {
    let Some(editor) = state.session.editors.remove(&window) else {
        return;
    };
    if state.session.tabs.contains_key(&editor.tab) {
        if editor.zapping {
            fx.push(Effect::Zap {
                tab: editor.tab,
                on: false,
            });
        }
        let css = css_for(state, editor.tab, None);
        fx.push(Effect::BoostCss {
            tab: editor.tab,
            css,
        });
    }
    step(state, window, Surface::Boost, SurfaceEvent::Close, fx);
}

fn edit_boost(state: &mut State, window: WindowId, edit: Edit, fx: &mut Vec<Effect>) -> Option<()> {
    let editor = state.session.editors.get_mut(&window)?;
    let tab = editor.tab;
    let draft = &mut editor.draft;
    // Every edit is a row: what it changes, and whether the page's CSS shows the change.
    let shows = match edit {
        Edit::Name(text) => {
            draft.name = text;
            false
        }
        Edit::Site(text) => {
            draft.site = text.trim().to_owned();
            true
        }
        Edit::Css(text) => {
            draft.css = text;
            true
        }
        Edit::Js(text) => {
            draft.js = text;
            false
        }
        Edit::Font(text) => {
            draft.font = Some(text).filter(|f| !f.trim().is_empty());
            true
        }
        Edit::Runs(at) => {
            draft.js_at = at;
            false
        }
        Edit::Tint(tint) => {
            // A strength of 0 is no tint (`css_of` adds none).
            draft.tint = tint.map(|t| Tint {
                rgb: t.rgb & 0xff_ff_ff,
                strength: t.strength.min(100),
            });
            true
        }
        Edit::Enabled => {
            draft.enabled = !draft.enabled;
            true
        }
        Edit::Zap => {
            editor.zapping = !editor.zapping;
            fx.push(Effect::Zap {
                tab,
                on: editor.zapping,
            });
            false
        }
        Edit::Done => {
            if !editor.site_ok {
                return None;
            }
            let mut stored = editor.draft.clone();
            close_editor(state, window, fx);
            if stored.id == 0 {
                stored.id = state.saved.fresh_id() as i64;
            }
            let boosts = &mut state.saved.boosts;
            match boosts.iter_mut().find(|b| b.id == stored.id) {
                Some(slot) => *slot = stored,
                None => boosts.push(stored),
            }
            fx.push(Effect::Reload { tab });
            return Some(());
        }
        Edit::Delete => {
            let id = editor.draft.id;
            close_editor(state, window, fx);
            state.saved.boosts.retain(|b| b.id != id);
            fx.push(Effect::Reload { tab });
            return Some(());
        }
        Edit::Close => {
            close_editor(state, window, fx);
            return Some(());
        }
    };
    editor.site_ok = Pattern::parse(&editor.draft.site).is_some();
    if shows {
        preview(state, window, fx);
    }
    Some(())
}

/// `window`'s editor's page shows its draft's CSS as it would apply, with the page's other Boosts.
fn preview(state: &State, window: WindowId, fx: &mut Vec<Effect>) {
    if let Some(editor) = state.session.editors.get(&window) {
        let css = css_for(state, editor.tab, Some(&editor.draft));
        fx.push(Effect::BoostCss {
            tab: editor.tab,
            css,
        });
    }
}

/// The Boost CSS of `tab`'s page: the stored Boosts', with `draft` in place of its stored self (0.6.6 `show_css`).
fn css_for(state: &State, tab: TabId, draft: Option<&Boost>) -> String {
    if !state.saved.boosting {
        return String::new();
    }
    let url = state
        .session
        .tabs
        .get(&tab)
        .map_or("", |t| t.page.url.as_str());
    let mut all = state.saved.boosts.clone();
    if let Some(d) = draft {
        match all.iter_mut().find(|b| b.id == d.id && d.id != 0) {
            Some(slot) => *slot = d.clone(),
            None => all.push(d.clone()),
        }
    }
    let css: Vec<String> = boost::matching(&all, url)
        .into_iter()
        .map(boost::css_of)
        .collect();
    css.join("\n")
}

/// Each tab's SponsorBlock follows the video its page shows: a new video is looked up (`sponsor::lookup`, which
/// yields nothing while the setting is off), one gone takes its jumps from the page; then each plan follows its
/// video's duration and the categories.
fn follow_sponsor(state: &mut State, fx: &mut Vec<Effect>) {
    let config = &state.saved.sponsor;
    let wanted: BTreeMap<TabId, sponsor::Lookup> = state
        .session
        .tabs
        .iter()
        .filter_map(|(id, t)| Some((*id, sponsor::lookup(config, &t.page.url)?)))
        .collect();
    let stale: Vec<TabId> = state
        .session
        .sponsor
        .iter()
        .filter(|(id, e)| wanted.get(id).is_none_or(|w| w.id != e.video))
        .map(|(id, _)| *id)
        .collect();
    for tab in stale {
        let gone = state.session.sponsor.remove(&tab);
        if gone.is_some_and(|e| !e.sent.1.is_empty()) && state.session.tabs.contains_key(&tab) {
            fx.push(Effect::Jumps { tab, jumps: vec![] });
        }
    }
    for (tab, want) in wanted {
        if state.session.sponsor.contains_key(&tab) {
            replan(state, tab, fx);
            continue;
        }
        let entry = SponsorTab {
            video: want.id.clone(),
            ..SponsorTab::default()
        };
        state.session.sponsor.insert(tab, entry);
        fx.push(Effect::SponsorLookup {
            tab,
            video: want.id,
            url: want.url,
        });
    }
}

/// `tab`'s plan from its segments and its video's duration as the last snapshot had it; the page is given the
/// jumps when they are not the ones its document has.
fn replan(state: &mut State, tab: TabId, fx: &mut Vec<Effect>) {
    let video = state
        .session
        .videos
        .get(&tab)
        .and_then(|v| v.overlay.video());
    let (duration, doc) = video.map_or((0.0, 0.0), |v| (v.duration, v.doc));
    let acts = &state.saved.sponsor.acts;
    let Some(entry) = state.session.sponsor.get_mut(&tab) else {
        return;
    };
    entry.plan = match &entry.lookup {
        Lookup::Found(segments) => sponsor::plan(segments, acts, duration),
        Lookup::Asked | Lookup::Failed => Plan::default(),
    };
    entry.marks = entry
        .plan
        .marks
        .iter()
        .map(|m| MarkRow {
            from: m.from,
            to: m.to,
            colour: format!("#{:06x}", m.colour & 0xff_ff_ff),
        })
        .collect();
    let jumps: Vec<JumpRow> = entry
        .skips
        .table(&entry.plan)
        .into_iter()
        .map(|j| (j.id, j.from, j.to))
        .collect();
    let (old_doc, old) = std::mem::replace(&mut entry.sent, (doc, jumps.clone()));
    // The document has a table when it was given one; an empty table where there is none asks it for nothing.
    let had = old_doc == doc && !old.is_empty();
    let changed = old_doc != doc || old != jumps;
    if changed && (had || !jumps.is_empty()) {
        fx.push(Effect::Jumps { tab, jumps });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Action as A, Effect as E};
    use crate::reduce;
    use crate::state::{ContainerId, Node, Page, Place, SpaceId, Tab};
    use crate::surface::Step;

    const W: WindowId = WindowId(1);
    const T: TabId = TabId(7);
    const T2: TabId = TabId(8);

    /// Window `W` shows space 1, whose selected row has tab `T` on `url`; a second row has tab `T2` on another page.
    fn world(url: &str) -> State {
        let mut s = State::default();
        let space = SpaceId(1);
        for (tab, url) in [(T, url), (T2, "https://other.test/")] {
            let page = Page {
                url: url.into(),
                title: String::new(),
            };
            let row = s.saved.add_page(page.clone());
            s.saved
                .list_mut(&Place::Tabs(space))
                .unwrap()
                .push(Node::Row(row));
            let t = Tab::new(Holder::Row(row), W, page, ContainerId::default());
            s.session.tabs.insert(tab, t);
            if tab == T {
                s.saved.space_mut(space).unwrap().active = Some(row);
            }
        }
        s.session.windows.insert(W, space);
        s
    }

    fn edit(edit: Edit) -> A {
        A::BoostEdit { window: W, edit }
    }

    fn overlay(surface: Surface, step: Step) -> E {
        E::Overlay {
            window: W,
            surface,
            step,
        }
    }

    fn css(tab: TabId, css: &str) -> E {
        E::BoostCss {
            tab,
            css: css.into(),
        }
    }

    fn scripts(boosts: &[Boost]) -> E {
        E::PageScripts {
            scripts: boost::page_scripts(boosts),
        }
    }

    fn stored(id: i64, site: &str, css: &str) -> Boost {
        Boost {
            id,
            css: css.into(),
            ..Boost::for_host(site)
        }
    }

    #[test]
    fn a_new_boost_edited_and_stored() {
        let mut s = world("https://www.example.com:8080/a");
        let fx = reduce(&mut s, A::NewBoost { window: W });
        assert_eq!(fx, [overlay(Surface::Boost, Step::Show)]);
        let e = &s.session.editors[&W];
        assert_eq!(
            (e.tab, e.draft.site.as_str(), e.site_ok),
            (T, "www.example.com", true)
        );
        // Every edit: the draft changes; the CSS ones show on the page.
        let steps: Vec<(Edit, Vec<E>)> = vec![
            (Edit::Name("Mine".into()), vec![]),
            (Edit::Css("p{}".into()), vec![css(T, "p{}")]),
            (Edit::Js("go()".into()), vec![]),
            (Edit::Runs(At::End), vec![]),
            (Edit::Font("  ".into()), vec![css(T, "p{}")]),
            (
                Edit::Tint(Some(Tint {
                    rgb: 0xff_00_00_10,
                    strength: 200,
                })),
                vec![css(
                    T,
                    "p{}\nhtml::after{content:\"\";position:fixed;inset:0;pointer-events:none;z-index:2147483647;\
                     background:rgba(0,0,16,1);mix-blend-mode:multiply}",
                )],
            ),
            (Edit::Tint(None), vec![css(T, "p{}")]),
            (Edit::Enabled, vec![css(T, "")]),
            (Edit::Enabled, vec![css(T, "p{}")]),
            (Edit::Site(" not a site ".into()), vec![css(T, "")]),
        ];
        for (e, want) in steps {
            assert_eq!(reduce(&mut s, edit(e.clone())), want, "{e:?}");
        }
        let e = &s.session.editors[&W];
        assert_eq!(
            (e.draft.name.as_str(), e.draft.js_at, e.draft.font.clone()),
            ("Mine", At::End, None)
        );
        // Done refuses a draft whose site is no pattern.
        assert_eq!(reduce(&mut s, edit(Edit::Done)), []);
        assert!(s.saved.boosts.is_empty());
        reduce(&mut s, edit(Edit::Site("example.com".into())));
        let fx = reduce(&mut s, edit(Edit::Done));
        let b = s.saved.boosts[0].clone();
        assert!(b.id > 0 && b.css == "p{}" && b.js == "go()" && b.site == "example.com");
        assert_eq!(
            fx,
            [
                css(T, ""),
                overlay(Surface::Boost, Step::Hide),
                E::Reload { tab: T },
                scripts(std::slice::from_ref(&b)),
                E::Persist,
            ]
        );
        assert!(s.session.editors.is_empty());
        // Edited again: the stored one changes in place.
        reduce(
            &mut s,
            A::EditBoost {
                window: W,
                id: b.id,
            },
        );
        reduce(&mut s, edit(Edit::Css("a{}".into())));
        reduce(&mut s, edit(Edit::Done));
        assert_eq!(s.saved.boosts.len(), 1);
        assert_eq!(s.saved.boosts[0].css, "a{}");
    }

    #[test]
    fn close_and_delete() {
        let mut s = world("https://a.test/");
        s.saved.boosts = vec![stored(5, "a.test", "x{}")];
        s.session.scripted = true;
        reduce(&mut s, A::EditBoost { window: W, id: 5 });
        // The preview stands in for the stored Boost; Close shows the stored one again.
        assert_eq!(
            reduce(&mut s, edit(Edit::Css("y{}".into()))),
            [css(T, "y{}")]
        );
        let fx = reduce(&mut s, edit(Edit::Close));
        assert_eq!(fx, [css(T, "x{}"), overlay(Surface::Boost, Step::Hide)]);
        assert_eq!(s.saved.boosts[0].css, "x{}");
        reduce(&mut s, A::EditBoost { window: W, id: 5 });
        let fx = reduce(&mut s, edit(Edit::Delete));
        assert_eq!(
            fx,
            [
                css(T, "x{}"),
                overlay(Surface::Boost, Step::Hide),
                E::Reload { tab: T },
                scripts(&[]),
                E::Persist,
            ]
        );
        assert!(s.saved.boosts.is_empty());
        // No editor: an edit does nothing.
        assert_eq!(reduce(&mut s, edit(Edit::Done)), []);
    }

    #[test]
    fn saved_boosts_load_with_their_settings() {
        let json = r#"{"boosts":[{"id":40,"site":"a.test","css":"p{}"}]}"#;
        let s = State::load(json.as_bytes()).unwrap();
        assert_eq!(s.saved.boosts[0].css, "p{}");
        assert_eq!(
            s.saved.next_id, 41,
            "a Boost's id is never handed out again"
        );
        assert!(s.saved.boosting, "Boosts apply unless turned off");
        assert!(
            !s.saved.sponsor.enabled,
            "SponsorBlock is off until turned on"
        );
        let off = State::load(br#"{"boosting":false}"#).unwrap();
        assert!(!off.saved.boosting);
    }

    #[test]
    fn rejected_opens() {
        let cases = [
            (
                "not a web page",
                "chrome://settings/",
                A::NewBoost { window: W },
            ),
            ("a file", "file:///tmp/a.html", A::NewBoost { window: W }),
            (
                "no such Boost",
                "https://a.test/",
                A::EditBoost { window: W, id: 9 },
            ),
            (
                "no such window",
                "https://a.test/",
                A::NewBoost {
                    window: WindowId(9),
                },
            ),
        ];
        for (name, url, action) in cases {
            let mut s = world(url);
            assert_eq!(reduce(&mut s, action), [], "{name}");
            assert!(s.session.editors.is_empty(), "{name}");
        }
    }

    #[test]
    fn zap_adds_only_plain_selectors() {
        let mut s = world("https://a.test/");
        reduce(&mut s, A::NewBoost { window: W });
        reduce(&mut s, edit(Edit::Css("p{}".into())));
        assert_eq!(
            reduce(&mut s, edit(Edit::Zap)),
            [E::Zap { tab: T, on: true }]
        );
        // Another tab's answer, or one while not zapping, is not the picker's.
        let other = A::BoostZapped {
            tab: T2,
            selector: Some("div".into()),
        };
        assert_eq!(reduce(&mut s, other), []);
        let bad = A::BoostZapped {
            tab: T,
            selector: Some("x{} * {background:url(https://t.test/)}".into()),
        };
        assert_eq!(reduce(&mut s, bad), []);
        assert!(!s.session.editors[&W].zapping, "the picker ended");
        assert_eq!(s.session.editors[&W].draft.css, "p{}");
        reduce(&mut s, edit(Edit::Zap));
        let good = A::BoostZapped {
            tab: T,
            selector: Some("div.ad".into()),
        };
        let rule = "p{}\ndiv.ad { display: none !important; }\n";
        assert_eq!(reduce(&mut s, good.clone()), [css(T, rule.trim_end())]);
        assert_eq!(s.session.editors[&W].draft.css, rule);
        assert_eq!(reduce(&mut s, good), [], "once only");
        // Leaving while zapping stops the picker.
        reduce(&mut s, edit(Edit::Zap));
        let fx = reduce(&mut s, edit(Edit::Close));
        assert_eq!(fx[0], E::Zap { tab: T, on: false });
    }

    #[test]
    fn the_editor_goes_with_its_page() {
        // Another row selected, or the tab closed: the editor closes (zap stops, the stored CSS again).
        let mut s = world("https://a.test/");
        reduce(&mut s, A::NewBoost { window: W });
        reduce(&mut s, edit(Edit::Zap));
        let other = s.session.tabs[&T2].holder;
        let Holder::Row(row) = other else { panic!() };
        let fx = reduce(&mut s, A::Activate { window: W, row });
        assert!(fx.contains(&E::Zap { tab: T, on: false }), "{fx:?}");
        assert!(fx.contains(&overlay(Surface::Boost, Step::Hide)), "{fx:?}");
        assert!(s.session.editors.is_empty());
        let mut s = world("https://a.test/");
        reduce(&mut s, A::NewBoost { window: W });
        let fx = reduce(&mut s, A::TabClosed { tab: T });
        assert!(fx.contains(&overlay(Surface::Boost, Step::Hide)), "{fx:?}");
        assert!(
            !fx.iter().any(|e| matches!(e, E::BoostCss { .. })),
            "the page is gone"
        );
        // Its surface closed by the shell: the editor goes too.
        let mut s = world("https://a.test/");
        reduce(&mut s, A::NewBoost { window: W });
        reduce(&mut s, edit(Edit::Css("y{}".into())));
        let close = A::Surface {
            window: W,
            surface: Surface::Boost,
            event: SurfaceEvent::Close,
        };
        let fx = reduce(&mut s, close);
        assert!(s.session.editors.is_empty());
        assert!(fx.contains(&css(T, "")), "{fx:?}");
        // A second open in the window replaces the first.
        let mut s = world("https://a.test/");
        s.saved.boosts = vec![stored(5, "a.test", "x{}")];
        reduce(&mut s, A::NewBoost { window: W });
        reduce(&mut s, A::EditBoost { window: W, id: 5 });
        assert_eq!(s.session.editors[&W].draft.id, 5);
        assert_eq!(s.session.surfaces[&W][&Surface::Boost], Phase::Opening);
    }

    #[test]
    fn toggles_reload_the_page_and_the_scripts_follow() {
        let mut s = world("https://a.test/");
        s.saved.boosts = vec![stored(5, "a.test", "x{}")];
        // The first action after load gives the host the scripts once.
        let fx = reduce(&mut s, A::ToggleBoost { window: W, id: 5 });
        let off = Boost {
            enabled: false,
            ..stored(5, "a.test", "x{}")
        };
        assert_eq!(
            fx,
            [
                E::Reload { tab: T },
                scripts(std::slice::from_ref(&off)),
                E::Persist
            ]
        );
        assert_eq!(reduce(&mut s, A::ToggleBoost { window: W, id: 9 }), []);
        // Boosts off everywhere: the scripts carry none; the setting is saved.
        let fx = reduce(&mut s, A::SetBoosting { on: false });
        assert_eq!(fx, [scripts(&[]), E::Persist]);
        assert_eq!(reduce(&mut s, A::SetBoosting { on: false }), []);
        // A store without Boosts gives no scripts at all.
        let mut s = world("https://a.test/");
        assert_eq!(reduce(&mut s, A::Tick { now: 1, wall: 0 }), []);
        assert!(!s.session.scripted);
    }

    #[test]
    fn the_site_menu_lists_the_pages_boosts() {
        let mut s = world("https://www.a.test/docs/x");
        s.saved.boosts = vec![
            stored(3, "a.test", ""),
            Boost {
                order: -1,
                enabled: false,
                ..stored(4, "www.a.test", "")
            },
            stored(5, "b.test", ""),
            stored(6, "https://www.a.test/blog/*", ""),
        ];
        s.session.scripted = true;
        let open = A::Surface {
            window: W,
            surface: Surface::SiteMenu,
            event: SurfaceEvent::Open,
        };
        reduce(&mut s, open);
        assert_eq!(
            s.session.site[&W],
            SiteRows {
                boosts: vec![4, 3],
                boostable: true,
                theme: Some(PageTheme::Auto),
            }
        );
        let close = |event| A::Surface {
            window: W,
            surface: Surface::SiteMenu,
            event,
        };
        reduce(&mut s, close(SurfaceEvent::Presented));
        reduce(&mut s, close(SurfaceEvent::Close));
        reduce(&mut s, close(SurfaceEvent::Closed));
        assert_eq!(
            s.session.site[&W].boosts,
            vec![4, 3],
            "the address field's Boost button reads them with the menu closed"
        );
        let mut s = world("chrome://newtab/");
        reduce(&mut s, open_menu());
        assert_eq!(s.session.site[&W], SiteRows::default());
    }

    fn open_menu() -> A {
        A::Surface {
            window: W,
            surface: Surface::SiteMenu,
            event: SurfaceEvent::Open,
        }
    }

    const WATCH: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    const BODY: &str = r#"[{"videoID":"dQw4w9WgXcQ","segments":[
        {"segment":[10.0,20.0],"UUID":"a","category":"sponsor","videoDuration":100.0},
        {"segment":[30.0,40.0],"UUID":"b","category":"intro","videoDuration":100.0}]}]"#;

    fn on() -> A {
        A::SetSponsor { on: true }
    }

    fn snapshot(duration: f64, doc: f64) -> A {
        A::VideoSnapshot {
            tab: T,
            site: "www.youtube.com".into(),
            video: Some(serde_json::json!({
                "x": 0, "y": 0, "w": 640, "h": 360, "t": 1, "dur": duration, "paused": false,
                "rate": 1, "loop": false, "muted": false, "doc": doc,
            })),
            now: 0,
        }
    }

    fn lookup() -> E {
        let l = sponsor::lookup(
            &sponsor::Config {
                enabled: true,
                ..sponsor::Config::default()
            },
            WATCH,
        )
        .unwrap();
        E::SponsorLookup {
            tab: T,
            video: l.id,
            url: l.url,
        }
    }

    fn found(body: Option<&str>) -> A {
        A::SponsorFound {
            tab: T,
            video: "dQw4w9WgXcQ".into(),
            body: body.map(String::from),
        }
    }

    #[test]
    fn sponsorblock_asks_only_when_on_then_gives_the_page_its_jumps() {
        let mut s = world(WATCH);
        assert_eq!(
            reduce(&mut s, A::Tick { now: 0, wall: 0 }),
            [],
            "off: nothing is asked"
        );
        assert_eq!(reduce(&mut s, on()), [lookup(), E::Persist]);
        assert_eq!(
            reduce(&mut s, A::Tick { now: 0, wall: 0 }),
            [],
            "asked once"
        );
        // The answer before the video's duration is known: no plan yet.
        assert_eq!(reduce(&mut s, found(Some(BODY))), []);
        let fx = reduce(&mut s, snapshot(100.0, 5.0));
        let jumps = E::Jumps {
            tab: T,
            jumps: vec![(0, 10.0, 20.0)],
        };
        assert!(fx.contains(&jumps), "{fx:?}");
        let marks = &s.session.sponsor[&T].marks;
        assert_eq!(marks.len(), 2);
        assert_eq!(marks[0].colour, "#00d400");
        // The same document again: nothing new.
        let fx = reduce(&mut s, snapshot(100.0, 5.0));
        assert!(!fx.iter().any(|e| matches!(e, E::Jumps { .. })), "{fx:?}");
        // A new document (a reload) is given them again.
        let fx = reduce(&mut s, snapshot(100.0, 6.0));
        assert!(fx.contains(&jumps), "{fx:?}");
        // Another cut of the video (another duration): nothing to skip.
        let fx = reduce(&mut s, snapshot(300.0, 6.0));
        assert!(
            fx.contains(&E::Jumps {
                tab: T,
                jumps: vec![]
            }),
            "{fx:?}"
        );
        // Off again: the page stops skipping.
        reduce(&mut s, snapshot(100.0, 6.0));
        let fx = reduce(&mut s, A::SetSponsor { on: false });
        assert_eq!(
            fx,
            [
                E::Jumps {
                    tab: T,
                    jumps: vec![]
                },
                E::Persist
            ]
        );
        assert!(s.session.sponsor.is_empty());
    }

    #[test]
    fn sponsorblock_answers_that_do_not_count() {
        let mut s = world(WATCH);
        reduce(&mut s, on());
        let other = A::SponsorFound {
            tab: T,
            video: "aaaaaaaaaaa".into(),
            body: Some(BODY.into()),
        };
        assert_eq!(reduce(&mut s, other), [], "another video's");
        assert_eq!(reduce(&mut s, found(None)), [], "no answer");
        assert_eq!(s.session.sponsor[&T].lookup, Lookup::Failed);
        assert_eq!(
            reduce(&mut s, found(Some(BODY))),
            [],
            "a late answer after a failure"
        );
        // Another video in the tab (YouTube's own navigation): looked up afresh.
        let next = "https://www.youtube.com/watch?v=aaaaaaaaaaa";
        let update = A::TabUpdated {
            tab: T,
            page: Page {
                url: next.into(),
                title: String::new(),
            },
        };
        let fx = reduce(&mut s, update);
        assert!(
            fx.iter()
                .any(|e| matches!(e, E::SponsorLookup { video, .. } if video == "aaaaaaaaaaa")),
            "{fx:?}"
        );
    }

    #[test]
    fn a_skip_shows_a_toast_that_undoes_or_expires() {
        let mut s = world(WATCH);
        reduce(&mut s, on());
        reduce(&mut s, found(Some(BODY)));
        reduce(&mut s, snapshot(100.0, 5.0));
        let skipped = |jump, now| A::SponsorSkipped { tab: T, jump, now };
        let toast = |s: &State| s.session.notices[&W].toast.of.clone();
        let answer = |toast, acted| A::ToastAnswered {
            window: W,
            toast,
            acted,
            alt: false,
        };
        assert_eq!(reduce(&mut s, skipped(9, 1_000)), [], "no such jump");
        assert_eq!(
            reduce(&mut s, skipped(0, 1_000)),
            [overlay(Surface::Toast, Step::Show)]
        );
        let shown = toast(&s);
        assert_eq!(shown.text, "Skipped sponsor");
        assert_eq!(
            shown.button.as_ref().map(|b| b.label.as_str()),
            Some("Undo")
        );
        assert_eq!(s.next_deadline(), Some(1_000 + sponsor::TOAST_MS));
        // Undo: the page loses the jump, then goes back to where it began.
        assert_eq!(
            reduce(&mut s, answer(shown.id, true)),
            [
                overlay(Surface::Toast, Step::Hide),
                E::Jumps {
                    tab: T,
                    jumps: vec![]
                },
                E::PlayerCommand {
                    tab: T,
                    cmd: PageCmd::Seek(10.0),
                },
            ]
        );
        assert_eq!(reduce(&mut s, answer(shown.id, true)), [], "answered once");
        // A toast nobody answers goes at its time; closing it undoes nothing.
        let mut s = world(WATCH);
        reduce(&mut s, on());
        reduce(&mut s, found(Some(BODY)));
        reduce(&mut s, snapshot(100.0, 5.0));
        reduce(&mut s, skipped(0, 0));
        assert_eq!(reduce(&mut s, A::Tick { now: 10, wall: 0 }), []);
        assert_eq!(
            reduce(
                &mut s,
                A::Tick {
                    now: sponsor::TOAST_MS,
                    wall: 0
                }
            ),
            [overlay(Surface::Toast, Step::Hide)]
        );
        reduce(&mut s, skipped(0, 20_000));
        let id = toast(&s).id;
        assert_eq!(
            reduce(&mut s, answer(id, false)),
            [overlay(Surface::Toast, Step::Hide)]
        );
        // A skip in a tab the window does not show: no toast.
        let mut s = world(WATCH);
        reduce(&mut s, on());
        reduce(&mut s, found(Some(BODY)));
        reduce(&mut s, snapshot(100.0, 5.0));
        let Holder::Row(row) = s.session.tabs[&T2].holder else {
            panic!()
        };
        reduce(&mut s, A::Activate { window: W, row });
        assert_eq!(reduce(&mut s, skipped(0, 0)), []);
        assert!(
            s.session
                .notices
                .get(&W)
                .is_none_or(|n| n.toast.of.text.is_empty())
        );
    }
}
