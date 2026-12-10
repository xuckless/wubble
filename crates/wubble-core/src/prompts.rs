//! A site's permission requests as wubble 0.6.6's prompt, and the address field's indicators.
//!
//! Chrome keeps deciding: its `PermissionRequestManager` queues a tab's requests, remembers the answers (its content
//! settings and embargo) and makes one prompt at a time; the host is that prompt in a window wubble draws
//! (`engine/patches/hosted-permission-prompt.patch`) and reports it here ([`Asked`], `Action::PermissionAsked`) until
//! Chrome drops it (`Action::PermissionGone`). The store shows it as 0.6.6's prompt under the address field
//! (`Surface::Permission`, [`settle`]): "<site> wants to", Chrome's line for each request, the "Remember for this site"
//! toggle where Chrome can allow just this time, Block and Allow. A request Chrome asks quietly (its quiet UI) is a
//! badge in the address field instead; pressed, Chrome asks again out loud. The answer goes back to Chrome as one of
//! its prompt delegate's calls ([`call`], `Effect::Permission`).
//!
//! The indicators are Chrome's location-bar icons of a tab (camera or microphone in use, pop-ups or downloads blocked,
//! ...), which the host reads from Chrome's own models as they change (`Action::Indicators`); the shell draws them as
//! badges in the address field and their rows in the site menu, whose acts the host runs (`Effect::SiteAct`).
//!
// Ported from wubble 0.6.6 (tag v0.6.6, crates/wubble/src/prompt.rs `permission_text` and the prompt's answers;
// crates/wubble/src/menu.rs `popup_entries`), the owner's own.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::action::{Action, Effect};
use crate::boosting::shown_tab;
use crate::reduce::step;
use crate::state::{State, TabId, WindowId};
use crate::surface::{Phase, Surface, SurfaceEvent};

/// How Chrome asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Voice {
    /// A prompt the user answers.
    #[default]
    Loud,
    /// Chrome's quiet UI (notifications or location from a site it judged unwelcome): a badge, until pressed.
    Quiet,
}

/// A tab's permission prompt as the host reports it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Asked {
    /// The host's id of its prompt: an answer names it, so it never reaches a later prompt.
    pub prompt: u64,
    /// The requesting site as Chrome shows it for security (`a.test`); empty when it has none to show.
    pub site: String,
    /// Chrome's line for each request, written to follow "<site> wants to" ("Use your camera").
    pub lines: Vec<String>,
    /// Chrome can allow every request just this time (its one-time grants): the prompt offers to remember.
    pub once: bool,
    pub voice: Voice,
}

/// What a window's prompt shows (`Session::prompting`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompting {
    pub tab: TabId,
    pub prompt: u64,
    pub voice: Voice,
    pub text: PromptText,
}

/// The prompt's words (0.6.6's `PromptText`); for a quiet one, the badge's label is the title and the lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptText {
    pub title: String,
    pub lines: Vec<String>,
    /// The toggle's words; empty: no toggle.
    pub remember: String,
    pub allow: String,
    pub block: String,
}

/// Chrome's prompt delegate's calls (`permissions::PermissionPrompt::Delegate`), by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionCall {
    /// Allowed from now on.
    Accept,
    /// Allowed this time only.
    AcceptThisTime,
    /// Blocked from now on.
    Deny,
    /// Not allowed this time; nothing remembered (Chrome counts it towards its embargo).
    Dismiss,
    /// Ask a quiet request out loud.
    SwitchToLoudPrompt,
}

/// One of Chrome's location-bar icons on a tab (`ContentSettingImageModel`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Indicator {
    /// The icon's kind, the host's word for Chrome's image type (`Popups`, `Camera`, `Downloads`, ...).
    pub kind: String,
    /// Chrome's tooltip ("Pop-ups blocked", "This site is using your camera").
    pub tip: String,
    /// Chrome blocked something (rather than something being in use).
    pub blocked: bool,
    /// How many: the pop-ups blocked; 0 where Chrome counts nothing.
    #[serde(default)]
    pub count: u32,
}

/// What the site menu's indicator rows ask the host for, on the window's page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SiteAct {
    /// Open the pop-ups Chrome blocked (0.6.6's "Open the Blocked Pop-ups").
    OpenPopups,
    /// Allow the site's pop-ups from now on (0.6.6's "Always Allow Pop-ups on <site>").
    AllowPopups,
    /// Allow the site's automatic downloads from now on (Chrome's downloads bubble's Allow).
    AllowDownloads,
    /// Chrome's settings page for the site (decisions.md: wubble's Settings links to Chrome's).
    SiteSettings,
}

/// Chrome's call for a prompt's answer: Allow or Block (`allow`), remembered or not (`remember`). Without the toggle
/// (Chrome has no one-time grant for a request, or it asked quietly) Chrome's own Allow and Block, which last.
pub fn call(asked: &Asked, allow: bool, remember: bool) -> PermissionCall {
    use PermissionCall::*;
    let toggle = asked.once && asked.voice == Voice::Loud;
    match (allow, remember || !toggle) {
        (true, true) => Accept,
        (true, false) => AcceptThisTime,
        (false, true) => Deny,
        (false, false) => Dismiss,
    }
}

/// The prompt's words (0.6.6's `permission_text`, its strings, which follow Chromium's components/permissions:
/// "<site> wants to" over Chrome's lines).
pub fn text(asked: &Asked) -> PromptText {
    let who = if asked.site.is_empty() {
        "This page"
    } else {
        &asked.site
    };
    let quiet = asked.voice == Voice::Quiet;
    PromptText {
        title: if quiet {
            format!("Blocked quietly: {who} wants to")
        } else {
            format!("{who} wants to")
        },
        lines: asked.lines.clone(),
        remember: if asked.once && !quiet {
            "Remember for this site".into()
        } else {
            String::new()
        },
        allow: "Allow".into(),
        block: "Block".into(),
    }
}

/// The prompts' and indicators' actions. `None` is a rejected action (it changed nothing).
pub(crate) fn apply(state: &mut State, action: Action, fx: &mut Vec<Effect>) -> Option<()> {
    let session = &mut state.session;
    match action {
        Action::PermissionAsked { tab, asked } => {
            session.tabs.contains_key(&tab).then_some(())?;
            session.prompts.insert(tab, asked);
        }
        // only the prompt it names: Chrome drops one prompt as it makes the next
        Action::PermissionGone { tab, prompt } => {
            session.prompts.get(&tab).filter(|a| a.prompt == prompt)?;
            session.prompts.remove(&tab);
        }
        Action::AnswerPermission {
            window,
            prompt,
            allow,
            remember,
        } => {
            let shown = session.prompting.get(&window)?;
            (shown.prompt == prompt && shown.voice == Voice::Loud).then_some(())?;
            let tab = shown.tab;
            let asked = session.prompts.remove(&tab)?;
            fx.push(Effect::Permission {
                tab,
                prompt,
                call: call(&asked, allow, remember),
            });
        }
        Action::ShowQuietPermission { window, prompt } => {
            let shown = session.prompting.get(&window)?;
            (shown.prompt == prompt && shown.voice == Voice::Quiet).then_some(())?;
            fx.push(Effect::Permission {
                tab: shown.tab,
                prompt,
                call: PermissionCall::SwitchToLoudPrompt,
            });
        }
        Action::Indicators { tab, indicators } => {
            session.tabs.contains_key(&tab).then_some(())?;
            if indicators.is_empty() {
                session.indicators.remove(&tab);
            } else {
                session.indicators.insert(tab, indicators);
            }
        }
        Action::SiteAct { window, act } => {
            let tab = shown_tab(state, window)?;
            fx.push(Effect::SiteAct { tab, act });
        }
        _ => return None,
    }
    Some(())
}

/// After every action: prompts and indicators of tabs gone go; each window shows its selected tab's prompt, else one of
/// its other tabs' (a split's other page), and `Surface::Permission` is open while that prompt is loud.
pub(crate) fn settle(state: &mut State, fx: &mut Vec<Effect>) {
    let session = &mut state.session;
    let tabs = &session.tabs;
    session.prompts.retain(|t, _| tabs.contains_key(t));
    session.indicators.retain(|t, _| tabs.contains_key(t));
    let windows: Vec<WindowId> = session.windows.keys().copied().collect();
    let mut prompting = BTreeMap::new();
    for &window in &windows {
        let session = &state.session;
        let mine = |t: &TabId| session.tabs.get(t).is_some_and(|tab| tab.window == window);
        let tab = shown_tab(state, window)
            .filter(|t| session.prompts.contains_key(t))
            .or_else(|| session.prompts.keys().copied().find(mine));
        if let Some((tab, asked)) = tab.and_then(|t| Some((t, session.prompts.get(&t)?))) {
            let row = Prompting {
                tab,
                prompt: asked.prompt,
                voice: asked.voice,
                text: text(asked),
            };
            prompting.insert(window, row);
        }
    }
    state.session.prompting = prompting;
    for window in windows {
        let loud = state
            .session
            .prompting
            .get(&window)
            .is_some_and(|p| p.voice == Voice::Loud);
        let phase = state
            .session
            .surfaces
            .get(&window)
            .and_then(|s| s.get(&Surface::Permission));
        let shown = matches!(phase, Some(Phase::Opening | Phase::Open));
        let event = match (shown, loud) {
            (false, true) => SurfaceEvent::Open,
            (true, false) => SurfaceEvent::Close,
            _ => continue,
        };
        step(state, window, Surface::Permission, event, fx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{Action as A, Effect as E};
    use crate::reduce;
    use crate::state::{ContainerId, Holder, Node, Page, Place, SpaceId, Tab};
    use crate::surface::Step;

    const W: WindowId = WindowId(1);
    const T: TabId = TabId(7);
    const T2: TabId = TabId(8);

    /// Window `W` shows space 1, whose selected row has tab `T`; a second row has tab `T2`.
    fn world() -> State {
        let mut s = State::default();
        let space = SpaceId(1);
        for (tab, url) in [(T, "https://a.test/"), (T2, "https://b.test/")] {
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

    fn asked(prompt: u64, once: bool, voice: Voice) -> Asked {
        Asked {
            prompt,
            site: "a.test".into(),
            lines: vec!["Use your camera".into()],
            once,
            voice,
        }
    }

    fn ask(tab: TabId, asked: Asked) -> A {
        A::PermissionAsked { tab, asked }
    }

    fn answer(prompt: u64, allow: bool, remember: bool) -> A {
        A::AnswerPermission {
            window: W,
            prompt,
            allow,
            remember,
        }
    }

    fn overlay(step: Step) -> E {
        E::Overlay {
            window: W,
            surface: Surface::Permission,
            step,
        }
    }

    fn permission(tab: TabId, prompt: u64, call: PermissionCall) -> E {
        E::Permission { tab, prompt, call }
    }

    fn phase(s: &State) -> Option<Phase> {
        s.session
            .surfaces
            .get(&W)
            .and_then(|p| p.get(&Surface::Permission))
            .copied()
    }

    #[test]
    fn every_answer_is_one_of_chromes_calls() {
        use PermissionCall::*;
        // (once, voice, allow, remember) → call
        let cases = [
            (true, Voice::Loud, true, true, Accept),
            (true, Voice::Loud, true, false, AcceptThisTime),
            (true, Voice::Loud, false, true, Deny),
            (true, Voice::Loud, false, false, Dismiss),
            // no toggle: Chrome's Allow and Block, whatever the toggle said
            (false, Voice::Loud, true, false, Accept),
            (false, Voice::Loud, false, false, Deny),
            (false, Voice::Loud, true, true, Accept),
            (true, Voice::Quiet, true, false, Accept),
            (true, Voice::Quiet, false, false, Deny),
        ];
        for (once, voice, allow, remember, want) in cases {
            let a = asked(1, once, voice);
            assert_eq!(
                call(&a, allow, remember),
                want,
                "{once} {voice:?} {allow} {remember}"
            );
        }
    }

    #[test]
    fn the_words_are_0_6_6s() {
        let t = text(&asked(1, true, Voice::Loud));
        assert_eq!(t.title, "a.test wants to");
        assert_eq!(t.lines, ["Use your camera"]);
        assert_eq!(t.remember, "Remember for this site");
        assert_eq!((t.allow.as_str(), t.block.as_str()), ("Allow", "Block"));
        // no one-time grant: no toggle
        assert_eq!(text(&asked(1, false, Voice::Loud)).remember, "");
        // no site to show
        let opaque = Asked {
            site: String::new(),
            ..asked(1, true, Voice::Loud)
        };
        assert_eq!(text(&opaque).title, "This page wants to");
        // quiet: the badge's words, no toggle
        let quiet = text(&asked(1, true, Voice::Quiet));
        assert_eq!(quiet.title, "Blocked quietly: a.test wants to");
        assert_eq!(quiet.remember, "");
    }

    #[test]
    fn a_loud_prompt_opens_and_its_answer_goes_to_chrome_once() {
        let mut s = world();
        let fx = reduce(&mut s, ask(T, asked(5, true, Voice::Loud)));
        assert_eq!(fx, [overlay(Step::Show)]);
        assert_eq!(s.session.prompting[&W].tab, T);
        assert_eq!(s.session.prompting[&W].text.title, "a.test wants to");
        let fx = reduce(&mut s, answer(5, true, false));
        assert_eq!(
            fx,
            [
                permission(T, 5, PermissionCall::AcceptThisTime),
                overlay(Step::Hide)
            ],
            "closed before it was presented: hidden at once"
        );
        assert!(s.session.prompts.is_empty() && s.session.prompting.is_empty());
        assert_eq!(reduce(&mut s, answer(5, true, false)), [], "answered once");
    }

    #[test]
    fn an_answer_reaches_only_the_prompt_it_names() {
        let mut s = world();
        reduce(&mut s, ask(T, asked(5, true, Voice::Loud)));
        assert_eq!(reduce(&mut s, answer(4, true, true)), [], "a stale prompt");
        let other = A::AnswerPermission {
            window: WindowId(9),
            prompt: 5,
            allow: true,
            remember: true,
        };
        assert_eq!(reduce(&mut s, other), [], "another window");
        let quiet = A::ShowQuietPermission {
            window: W,
            prompt: 5,
        };
        assert_eq!(reduce(&mut s, quiet), [], "a loud prompt is not quiet");
        assert_eq!(s.session.prompts[&T].prompt, 5);
    }

    #[test]
    fn chrome_dropping_its_prompt_closes_it() {
        let mut s = world();
        reduce(&mut s, ask(T, asked(5, true, Voice::Loud)));
        let presented = A::Surface {
            window: W,
            surface: Surface::Permission,
            event: SurfaceEvent::Presented,
        };
        reduce(&mut s, presented);
        assert_eq!(phase(&s), Some(Phase::Open));
        // another prompt's going changes nothing
        let gone = |prompt| A::PermissionGone { tab: T, prompt };
        assert_eq!(reduce(&mut s, gone(4)), []);
        assert_eq!(reduce(&mut s, gone(5)), [overlay(Step::ClearGlass)]);
        assert_eq!(phase(&s), Some(Phase::Closing));
        // the next one opens it again as it leaves
        let fx = reduce(&mut s, ask(T, asked(6, true, Voice::Loud)));
        assert_eq!(fx, [overlay(Step::Show)]);
        assert_eq!(s.session.prompting[&W].prompt, 6);
    }

    #[test]
    fn a_quiet_request_is_a_badge_until_pressed() {
        let mut s = world();
        let fx = reduce(&mut s, ask(T, asked(5, true, Voice::Quiet)));
        assert_eq!(fx, [], "no prompt");
        assert_eq!(s.session.prompting[&W].voice, Voice::Quiet);
        assert_eq!(
            reduce(&mut s, answer(5, true, true)),
            [],
            "not answered from a badge"
        );
        let press = A::ShowQuietPermission {
            window: W,
            prompt: 5,
        };
        let fx = reduce(&mut s, press);
        assert_eq!(fx, [permission(T, 5, PermissionCall::SwitchToLoudPrompt)]);
        // Chrome drops the quiet prompt and makes a loud one
        reduce(&mut s, A::PermissionGone { tab: T, prompt: 5 });
        let fx = reduce(&mut s, ask(T, asked(6, true, Voice::Loud)));
        assert_eq!(fx, [overlay(Step::Show)]);
    }

    #[test]
    fn a_window_shows_its_selected_tabs_prompt_first() {
        let mut s = world();
        reduce(&mut s, ask(T2, asked(8, false, Voice::Loud)));
        assert_eq!(s.session.prompting[&W].tab, T2, "a split's other page");
        reduce(&mut s, ask(T, asked(7, false, Voice::Loud)));
        assert_eq!(s.session.prompting[&W].tab, T, "the selected one first");
        reduce(&mut s, A::TabClosed { tab: T });
        assert_eq!(s.session.prompting[&W].tab, T2);
        assert!(!s.session.prompts.contains_key(&T), "a closed tab's goes");
        // an unknown tab is not asked for
        assert_eq!(
            reduce(&mut s, ask(TabId(99), asked(9, true, Voice::Loud))),
            []
        );
        assert!(!s.session.prompts.contains_key(&TabId(99)));
    }

    #[test]
    fn indicators_follow_their_tab() {
        let mut s = world();
        let popups = Indicator {
            kind: "Popups".into(),
            tip: "Pop-ups blocked".into(),
            blocked: true,
            count: 2,
        };
        let set = |tab, indicators: Vec<Indicator>| A::Indicators { tab, indicators };
        reduce(&mut s, set(T, vec![popups.clone()]));
        assert_eq!(s.session.indicators[&T], [popups]);
        reduce(&mut s, set(T, vec![]));
        assert!(!s.session.indicators.contains_key(&T), "none: no row");
        reduce(&mut s, set(TabId(99), vec![]));
        assert!(s.session.indicators.is_empty(), "an unknown tab");
        let act = A::SiteAct {
            window: W,
            act: SiteAct::OpenPopups,
        };
        assert_eq!(
            reduce(&mut s, act),
            [E::SiteAct {
                tab: T,
                act: SiteAct::OpenPopups
            }],
            "on the window's shown page"
        );
    }
}
