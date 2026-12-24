//! The words `kssui`'s window and backend share.

pub mod secret;

use serde::{Deserialize, Serialize};

/// Which special characters a generated password may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Special {
    /// Letters and digits only.
    None,
    /// Only `- _ . ~`: they need no quoting in a shell, a URL or most forms.
    #[default]
    Safe,
    /// The full set, `!@#$%^&*()-_=+[]{};:,.<>?/~`.
    All,
}

/// What a generated password is made of.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerateOptions {
    /// 8 to 128 characters.
    pub length: u32,
    pub letters: bool,
    pub digits: bool,
    pub special: Special,
    /// Leave out `0 O 1 l I`, which are easy to misread.
    pub no_lookalikes: bool,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        GenerateOptions {
            length: 20,
            letters: true,
            digits: true,
            special: Special::Safe,
            no_lookalikes: false,
        }
    }
}

/// A generated password, and a rough measure of its strength.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Generated {
    pub password: String,
    /// Length times log2 of the characters it is drawn from.
    pub bits: u32,
}

/// A secret's passwords as the window may see them: names, never values.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretView {
    /// The password names, in order.
    pub names: Vec<String>,
    /// What Undo would undo ("update of 'github'"), while there is something.
    pub undo: Option<String>,
    /// Why the passwords cannot be changed here, if they cannot.
    pub unsupported: Option<String>,
    /// Whether the store is under git, so a deleted or replaced password can
    /// still be found in its history.
    pub git: bool,
}

/// What a change did: the secret as it is now, and what the store said.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changed {
    pub view: SecretView,
    pub notes: Vec<String>,
}

/// A value a password had before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastValue {
    /// When the change that ended it was committed.
    pub date: String,
    pub value: String,
}

/// How long an unlock from the window is to last.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeepFor {
    /// Whatever `KSS_LOCK_AFTER` or the config file says, else 15 minutes.
    #[default]
    Default,
    FiveMinutes,
    FifteenMinutes,
    OneHour,
    FourHours,
    EightHours,
}

impl KeepFor {
    pub const ALL: [KeepFor; 6] = [
        KeepFor::Default,
        KeepFor::FiveMinutes,
        KeepFor::FifteenMinutes,
        KeepFor::OneHour,
        KeepFor::FourHours,
        KeepFor::EightHours,
    ];

    pub fn label(self) -> &'static str {
        match self {
            KeepFor::Default => "Default",
            KeepFor::FiveMinutes => "5 minutes",
            KeepFor::FifteenMinutes => "15 minutes",
            KeepFor::OneHour => "1 hour",
            KeepFor::FourHours => "4 hours",
            KeepFor::EightHours => "8 hours",
        }
    }

    pub fn from_label(label: &str) -> KeepFor {
        KeepFor::ALL
            .into_iter()
            .find(|k| k.label() == label)
            .unwrap_or_default()
    }

    /// What `kss unlock --timeout` would be given; `None` for the default.
    pub fn timeout(self) -> Option<&'static str> {
        match self {
            KeepFor::Default => None,
            KeepFor::FiveMinutes => Some("5m"),
            KeepFor::FifteenMinutes => Some("15m"),
            KeepFor::OneHour => Some("1h"),
            KeepFor::FourHours => Some("4h"),
            KeepFor::EightHours => Some("8h"),
        }
    }
}

/// Whether the store is open, and for how long.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    /// Seconds until the agent locks the store again; `None` when it is locked.
    pub locks_in_secs: Option<u64>,
    /// The stores the unlocked key opens: one key at a time is unlocked, and a
    /// store with a key of its own is open only while its key is.
    #[serde(default)]
    pub open: Vec<String>,
}

impl Status {
    pub fn locked() -> Status {
        Status {
            locks_in_secs: None,
            open: Vec::new(),
        }
    }

    /// Whether `store` can be read now. With no store chosen, whether
    /// anything is unlocked.
    pub fn open_for(&self, store: Option<&str>) -> bool {
        self.unlocked() && store.is_none_or(|s| self.open.iter().any(|o| o == s))
    }

    pub fn unlocked(&self) -> bool {
        self.locks_in_secs.is_some()
    }

    /// "12m 03s", or "59s" under a minute.
    pub fn countdown(&self) -> String {
        match self.locks_in_secs {
            None => String::new(),
            Some(s) if s < 60 => format!("{s}s"),
            Some(s) => format!("{}m {:02}s", s / 60, s % 60),
        }
    }
}

/// A secret's contents, as the window can show them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shown {
    Text(String),
    /// Not text (a key file, an image): the window says so rather than print it.
    Binary {
        len: usize,
    },
}

impl Shown {
    pub fn from_bytes(bytes: &[u8]) -> Shown {
        match std::str::from_utf8(bytes) {
            Ok(text) => Shown::Text(text.to_string()),
            Err(_) => Shown::Binary { len: bytes.len() },
        }
    }
}

/// The stores the window can open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stores {
    /// What each is called: the default store first, then the named ones.
    pub names: Vec<String>,
    /// The one `KSS_STORE` names, if it is set.
    pub from_env: Option<String>,
}

impl Stores {
    /// Which store to use: the one in use while it is still there; else, as
    /// kssui starts, the one `KSS_STORE` names, the one chosen last time, or
    /// the first.
    pub fn pick(&self, in_use: Option<&str>, saved: Option<&str>) -> Option<String> {
        [in_use, self.from_env.as_deref(), saved]
            .into_iter()
            .flatten()
            .find(|want| self.names.iter().any(|name| name == want))
            .map(str::to_string)
            .or_else(|| self.names.first().cloned())
    }
}

/// The window's colours.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Theme {
    /// White and sky blue.
    #[default]
    Light,
    Dark,
    HighContrast,
    /// Light or Dark, as the system is set.
    System,
}

impl Theme {
    pub const ALL: [Theme; 4] = [
        Theme::Light,
        Theme::Dark,
        Theme::HighContrast,
        Theme::System,
    ];

    /// The name the style sheet and the saved choice use.
    pub fn id(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
            Theme::HighContrast => "contrast",
            Theme::System => "system",
        }
    }

    /// What the window calls it.
    pub fn label(self) -> &'static str {
        match self {
            Theme::Light => "Light",
            Theme::Dark => "Dark",
            Theme::HighContrast => "High contrast",
            Theme::System => "Follow system",
        }
    }

    /// The theme with this id; the default for one it does not know.
    pub fn from_id(id: &str) -> Theme {
        Theme::ALL
            .into_iter()
            .find(|t| t.id() == id)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locked_status_has_no_countdown() {
        assert!(!Status::locked().unlocked());
        assert_eq!(Status::locked().countdown(), "");
    }

    #[test]
    fn each_keep_for_choice_is_a_time_kss_accepts() {
        for keep in KeepFor::ALL {
            assert_eq!(KeepFor::from_label(keep.label()), keep);
            assert_eq!(keep.timeout().is_none(), keep == KeepFor::Default);
        }
    }

    #[test]
    fn a_store_is_open_only_while_its_own_key_is_unlocked() {
        let status = Status {
            locks_in_secs: Some(60),
            open: vec!["work".to_string()],
        };
        assert!(status.open_for(Some("work")));
        assert!(!status.open_for(Some("home")));
        assert!(status.open_for(None));
        assert!(!Status::locked().open_for(Some("work")));
    }

    #[test]
    fn the_countdown_reads_like_kss_status() {
        let left = |s| {
            Status {
                locks_in_secs: Some(s),
                open: Vec::new(),
            }
            .countdown()
        };
        assert_eq!(left(59), "59s");
        assert_eq!(left(60), "1m 00s");
        assert_eq!(left(723), "12m 03s");
    }

    #[test]
    fn a_saved_theme_comes_back_and_anything_else_is_the_default() {
        for theme in Theme::ALL {
            assert_eq!(Theme::from_id(theme.id()), theme);
        }
        assert_eq!(Theme::from_id("mauve"), Theme::Light);
        assert_eq!(Theme::default(), Theme::Light);
    }

    /// The lines setting colours in the style sheet's block that starts with
    /// `selector`.
    fn colours(selector: &str) -> Vec<&'static str> {
        let css: &'static str = include_str!("../../ui/input.css");
        let from = css.find(selector).expect(selector);
        css[from..]
            .lines()
            .skip(1)
            .map(str::trim)
            .take_while(|line| *line != "}")
            .filter(|line| line.starts_with("--color-") || line.starts_with("--panel-"))
            .collect()
    }

    #[test]
    fn following_a_dark_system_gives_the_dark_theme() {
        let dark = colours(":root[data-theme=\"dark\"] {");
        assert!(!dark.is_empty());
        assert_eq!(colours(":root[data-theme=\"system\"] {"), dark);
    }

    /// WCAG's relative luminance of a "#rrggbb" colour.
    fn luminance(hex: &str) -> f64 {
        let channel = |at: usize| {
            let c = f64::from(u8::from_str_radix(&hex[at..at + 2], 16).expect(hex)) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
    }

    fn ratio(a: &str, b: &str) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// WCAG 2.2, 1.4.3 (text, 4.5:1) and 1.4.11 (controls and focus, 3:1).
    #[test]
    fn every_theme_has_enough_contrast() {
        let blocks: [&[&str]; 3] = [
            &["@theme {", ":root {"],
            &["@theme {", ":root[data-theme=\"dark\"] {"],
            &["@theme {", ":root[data-theme=\"contrast\"] {"],
        ];
        for theme in blocks {
            let set: std::collections::HashMap<&str, &str> = theme
                .iter()
                .flat_map(|selector| colours(selector))
                .filter_map(|line| line.trim_end_matches(';').split_once(": "))
                .collect();
            let check = |text: &str, on: &str, least: f64| {
                let got = ratio(set[text], set[on]);
                assert!(got >= least, "{theme:?}: {text} on {on} is {got:.2}:1");
            };
            // The main area, then the header and sidebar.
            for (p, surface) in [
                ("--color-", "--color-surface"),
                ("--panel-", "--color-panel"),
            ] {
                let name = |what: &str| format!("{p}{what}");
                for text in ["fg", "muted", "danger", "ok"] {
                    check(&name(text), surface, 4.5);
                }
                check(&name("fg"), &name("hover"), 4.5);
                check(&name("on-selected"), &name("selected"), 4.5);
                check(&name("on-accent"), &name("accent"), 4.5);
                check(&name("on-accent"), &name("accent-hover"), 4.5);
                check(&name("control"), surface, 3.0);
                check(&name("accent"), surface, 3.0);
            }
            check("--color-on-danger", "--color-danger", 4.5);
            // The panel's inputs are filled with its own colour.
            assert_eq!(set["--panel-surface"], set["--color-panel"]);
        }
    }

    #[test]
    fn the_store_in_use_then_kss_store_then_the_last_choice() {
        let mut stores = Stores {
            names: ["default", "Work", "Home"].map(String::from).to_vec(),
            from_env: None,
        };
        let pick = |s: &Stores, now, saved| s.pick(now, saved).unwrap();
        assert_eq!(pick(&stores, None, None), "default");
        assert_eq!(pick(&stores, None, Some("Home")), "Home");
        assert_eq!(pick(&stores, None, Some("gone")), "default");
        stores.from_env = Some("Work".into());
        assert_eq!(pick(&stores, None, Some("Home")), "Work");
        assert_eq!(pick(&stores, Some("Home"), None), "Home");
        assert_eq!(pick(&stores, Some("gone"), None), "Work");
        assert_eq!(Stores::default().pick(None, Some("Home")), None);
    }

    #[test]
    fn text_is_shown_and_anything_else_is_only_counted() {
        assert_eq!(Shown::from_bytes(b"pw: one"), Shown::Text("pw: one".into()));
        assert_eq!(
            Shown::from_bytes(&[0xff, 0xfe, 0x00]),
            Shown::Binary { len: 3 }
        );
    }
}
