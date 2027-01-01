// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! i18n.rs — the words of the window, the tray and the editor in the language
//! of the settings.
//!
//! The English text in the code is the key. Each `i18n/<code>.json` maps it to
//! the text of one language; what a file lacks stays English. Australian and
//! British English are the text of the code itself, American English only
//! changes spellings. `{name}` in a text is filled in by `tf!`.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Code and name of every language, the first being the default.
pub const LANGUAGES: [(&str, &str); 8] = [
    ("en-AU", "English (Australia)"),
    ("en-GB", "English (United Kingdom)"),
    ("en-US", "English (United States)"),
    ("es", "Español"),
    ("it", "Italiano"),
    ("zh", "中文 (简体)"),
    ("uk", "Українська"),
    ("ru", "Русский"),
];

pub const DEFAULT: &str = LANGUAGES[0].0;

const FILES: [(&str, &str); 6] = [
    ("en-US", include_str!("../i18n/en-US.json")),
    ("es", include_str!("../i18n/es.json")),
    ("it", include_str!("../i18n/it.json")),
    ("zh", include_str!("../i18n/zh.json")),
    ("uk", include_str!("../i18n/uk.json")),
    ("ru", include_str!("../i18n/ru.json")),
];

type Words = HashMap<String, String>;

fn all() -> &'static HashMap<&'static str, Words> {
    static ALL: OnceLock<HashMap<&'static str, Words>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .iter()
            .map(|(code, text)| {
                let words = match serde_json::from_str::<Value>(text) {
                    Ok(Value::Object(map)) => map.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).collect(),
                    _ => {
                        log::warn!("the words of {code} cannot be read");
                        Words::new()
                    }
                };
                (*code, words)
            })
            .collect()
    })
}

static CURRENT: RwLock<&str> = RwLock::new(DEFAULT);

/// A known code, or the default one.
pub fn known(code: &str) -> &'static str {
    LANGUAGES.iter().find(|(c, _)| *c == code).map_or(DEFAULT, |(c, _)| c)
}

pub fn set(code: &str) {
    if let Ok(mut current) = CURRENT.write() {
        *current = known(code);
    }
}

pub fn current() -> &'static str {
    CURRENT.read().map_or(DEFAULT, |c| *c)
}

/// Take the language of the settings file.
pub fn from_settings() {
    let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    set(&config.language);
}

/// `english` in the current language.
pub fn t(english: &'static str) -> &'static str {
    t_in(current(), english)
}

/// `english` in the language `code`.
pub fn t_in(code: &str, english: &'static str) -> &'static str {
    all().get(code).and_then(|words| words.get(english)).map_or(english, String::as_str)
}

/// The names wallpapers give their settings: text → language → its words. Apart
/// from the window's own words, where "Light" is a weight of letters.
fn of_settings() -> &'static HashMap<String, Words> {
    static ALL: OnceLock<HashMap<String, Words>> = OnceLock::new();
    ALL.get_or_init(|| {
        serde_json::from_str(include_str!("../i18n/settings.json")).unwrap_or_else(|e| {
            log::warn!("the names of settings cannot be read: {e}");
            HashMap::new()
        })
    })
}

/// The name of a wallpaper's setting or choice in the current language; one
/// that is not known stays as its author wrote it.
pub fn setting(name: &str) -> &str {
    setting_in(current(), name)
}

#[cfg(test)]
pub fn has_setting(name: &str) -> bool {
    of_settings().contains_key(name)
}

fn setting_in<'a>(code: &str, name: &'a str) -> &'a str {
    of_settings().get(name).and_then(|words| words.get(code)).map_or(name, String::as_str)
}

/// `english` in the current language with `{name}` filled in.
pub fn f(english: &'static str, values: &[(&str, String)]) -> String {
    let mut out = t(english).to_owned();
    for (name, value) in values {
        out = out.replace(&format!("{{{name}}}"), value);
    }
    out
}

/// For the editor's page: its language and its words.
pub fn script() -> String {
    let words = all().get(current()).cloned().unwrap_or_default();
    format!(
        "window.WALLKILN_LANGUAGE = {};\nwindow.WALLKILN_WORDS = {};\n",
        serde_json::to_string(current()).unwrap_or_default(),
        serde_json::to_string(&words).unwrap_or_default()
    )
}

/// `t!("Save")`: the text in the language of the settings.
#[macro_export]
macro_rules! t {
    ($english:literal) => {
        $crate::i18n::t($english)
    };
}

/// `tf!("Video of {title} is ready.", title = name)`.
#[macro_export]
macro_rules! tf {
    ($english:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::f($english, &[$((stringify!($name), ($value).to_string())),*])
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_read_and_keeps_its_places() {
        for (code, text) in FILES {
            let map: serde_json::Map<String, Value> = serde_json::from_str(text).unwrap_or_else(|e| panic!("{code}: {e}"));
            for (english, there) in map {
                let there = there.as_str().unwrap_or_else(|| panic!("{code}: {english} is no text"));
                let places = |s: &str| {
                    let mut p: Vec<String> = s.split('{').skip(1).filter_map(|r| r.split_once('}')).map(|(n, _)| n.to_owned()).collect();
                    p.sort();
                    p
                };
                assert_eq!(places(&english), places(there), "{code}: {english}");
            }
        }
    }

    #[test]
    fn names_of_settings_are_known_in_every_language() {
        assert!(!of_settings().is_empty());
        for (name, words) in of_settings() {
            for code in ["es", "it", "zh", "uk", "ru"] {
                assert!(words.get(code).is_some_and(|w| !w.trim().is_empty()), "{code}: {name}");
            }
        }
        assert_eq!(setting_in("ru", "Light"), "Свет");
        assert_eq!(setting_in("en-US", "Colour"), "Color");
        assert_eq!(setting_in("en-AU", "Colour"), "Colour");
        assert_eq!(setting_in("ru", "Bar of my own"), "Bar of my own");
    }

    #[test]
    fn what_a_file_lacks_stays_english() {
        assert_eq!(f("No such text {x}", &[("x", "1".into())]), "No such text 1");
        assert_eq!(known("xx"), DEFAULT);
    }
}
