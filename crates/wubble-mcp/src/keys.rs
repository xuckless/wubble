//! `press_key`'s chords: a name with optional modifiers (`Control+Shift+ArrowLeft`) as the key
//! events DevTools' `Input.dispatchKeyEvent` takes. The key table is a subset of Puppeteer's
//! `USKeyboardLayout` (packages/puppeteer-core/src/common/USKeyboardLayout.ts, Apache-2.0).

/// DevTools' modifier bits (`Input.dispatchKeyEvent` `modifiers`).
pub const ALT: u8 = 1;
pub const CONTROL: u8 = 2;
pub const META: u8 = 4;
pub const SHIFT: u8 = 8;

const MODIFIERS: &[(&str, u8)] = &[
    ("Alt", ALT),
    ("Control", CONTROL),
    ("Ctrl", CONTROL),
    ("Meta", META),
    ("Cmd", META),
    ("Shift", SHIFT),
];

/// Named keys: key, code, Windows key code, text (Puppeteer's table).
const NAMED: &[(&str, &str, u32, &str)] = &[
    ("Enter", "Enter", 13, "\r"),
    ("Tab", "Tab", 9, ""),
    ("Backspace", "Backspace", 8, ""),
    ("Escape", "Escape", 27, ""),
    ("Space", "Space", 32, " "),
    ("ArrowUp", "ArrowUp", 38, ""),
    ("ArrowDown", "ArrowDown", 40, ""),
    ("ArrowLeft", "ArrowLeft", 37, ""),
    ("ArrowRight", "ArrowRight", 39, ""),
    ("Home", "Home", 36, ""),
    ("End", "End", 35, ""),
    ("PageUp", "PageUp", 33, ""),
    ("PageDown", "PageDown", 34, ""),
    ("Delete", "Delete", 46, ""),
    ("Insert", "Insert", 45, ""),
    ("F1", "F1", 112, ""),
    ("F2", "F2", 113, ""),
    ("F3", "F3", 114, ""),
    ("F4", "F4", 115, ""),
    ("F5", "F5", 116, ""),
    ("F6", "F6", 117, ""),
    ("F7", "F7", 118, ""),
    ("F8", "F8", 119, ""),
    ("F9", "F9", 120, ""),
    ("F10", "F10", 121, ""),
    ("F11", "F11", 122, ""),
    ("F12", "F12", 123, ""),
];

/// One key with its modifiers, as DevTools sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    pub modifiers: u8,
    pub key: String,
    pub code: String,
    pub key_code: u32,
    /// What the key types: none with Control, Alt or Meta held.
    pub text: String,
}

/// What a chord does in wubble's window rather than in the page: DevTools' key events never
/// reach the browser's shortcuts, so the relay does these itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserKey {
    Back,
    Forward,
    Reload,
}

/// `Alt+ArrowLeft`, `Control+R`.
pub fn parse(chord: &str) -> Result<Chord, String> {
    let parts: Vec<&str> = chord.split('+').collect();
    // `+` itself is the key when the chord ends in `++` or is `+`
    let (mods, key) = match chord {
        "+" => (&[][..], "+"),
        c if c.ends_with("++") => (&parts[..parts.len() - 2], "+"),
        _ => parts.split_last().map(|(k, m)| (m, *k)).unwrap_or_default(),
    };
    let mut modifiers = 0;
    for m in mods {
        let bit = MODIFIERS
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(m))
            .ok_or_else(|| {
                format!("unknown modifier {m:?} in {chord:?} (Alt, Control, Meta, Shift)")
            })?;
        modifiers |= bit.1;
    }
    let shift = modifiers & SHIFT != 0;
    let typing = modifiers & (ALT | CONTROL | META) == 0;
    let mut chars = key.chars();
    let (key, code, key_code, text) = match (chars.next(), chars.next()) {
        (Some(c), None) if c.is_ascii_alphabetic() => {
            let upper = c.to_ascii_uppercase();
            let shown = if shift { upper } else { c.to_ascii_lowercase() };
            (
                shown.to_string(),
                format!("Key{upper}"),
                u32::from(upper),
                shown.to_string(),
            )
        }
        (Some(c), None) if c.is_ascii_digit() => (
            c.to_string(),
            format!("Digit{c}"),
            u32::from(c),
            c.to_string(),
        ),
        (Some(c), None) => (c.to_string(), String::new(), 0, c.to_string()),
        _ => {
            let (k, code, n, text) = NAMED
                .iter()
                .find(|(k, ..)| k.eq_ignore_ascii_case(key))
                .ok_or_else(|| format!("unknown key {key:?} in {chord:?}"))?;
            let k = if *k == "Space" { " " } else { k };
            (k.to_string(), code.to_string(), *n, text.to_string())
        }
    };
    Ok(Chord {
        modifiers,
        key,
        code,
        key_code,
        text: if typing { text } else { String::new() },
    })
}

impl Chord {
    /// Back and forward (Alt+arrows), reload (F5, Control+R), as wubble's window has them.
    pub fn browser(&self) -> Option<BrowserKey> {
        match (self.modifiers, self.code.as_str()) {
            (ALT, "ArrowLeft") => Some(BrowserKey::Back),
            (ALT, "ArrowRight") => Some(BrowserKey::Forward),
            (0, "F5") | (CONTROL, "KeyR") => Some(BrowserKey::Reload),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords() {
        let a = parse("a").unwrap();
        assert_eq!(
            (a.key.as_str(), a.code.as_str(), a.key_code, a.text.as_str()),
            ("a", "KeyA", 65, "a")
        );
        let shift_a = parse("Shift+a").unwrap();
        assert_eq!(
            (
                shift_a.key.as_str(),
                shift_a.text.as_str(),
                shift_a.modifiers
            ),
            ("A", "A", SHIFT)
        );
        let select_all = parse("Control+A").unwrap();
        assert_eq!(
            (select_all.modifiers, select_all.text.as_str()),
            (CONTROL, ""),
            "no text with Control"
        );
        let enter = parse("enter").unwrap();
        assert_eq!(
            (enter.key.as_str(), enter.key_code, enter.text.as_str()),
            ("Enter", 13, "\r")
        );
        assert_eq!(parse("Space").unwrap().text, " ");
        assert_eq!(parse("7").unwrap().code, "Digit7");
        assert_eq!(parse("+").unwrap().key, "+");
        assert_eq!(parse("Shift++").unwrap().modifiers, SHIFT);
        assert_eq!(parse("Ctrl+Alt+Delete").unwrap().modifiers, CONTROL | ALT);
        assert!(parse("Hyper+a").unwrap_err().contains("unknown modifier"));
        assert!(parse("Banana").unwrap_err().contains("unknown key"));
        assert!(parse("").is_err());
    }

    #[test]
    fn browser_chords() {
        let cases = [
            ("Alt+ArrowLeft", Some(BrowserKey::Back)),
            ("Alt+ArrowRight", Some(BrowserKey::Forward)),
            ("F5", Some(BrowserKey::Reload)),
            ("Control+r", Some(BrowserKey::Reload)),
            ("ArrowLeft", None),
            ("Control+Shift+R", None),
            ("Control+T", None),
        ];
        for (chord, want) in cases {
            assert_eq!(parse(chord).unwrap().browser(), want, "{chord}");
        }
    }
}
