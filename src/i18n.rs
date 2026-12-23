//! Languages of the interface (Fluent). The texts are in `i18n/<language>/gyrex.ftl`, embedded
//! in the executable; English is the reference and the fallback. In the code: `tr!("message-id")`
//! or `tr!("message-id", name = value)`; ids and arguments are checked while compiling.

use std::sync::LazyLock;

use i18n_embed::fluent::{FluentLanguageLoader, fluent_language_loader};
use i18n_embed::unic_langid::LanguageIdentifier;
use i18n_embed::{DesktopLanguageRequester, LanguageLoader};
use serde::{Deserialize, Serialize};

#[derive(rust_embed::RustEmbed)]
#[folder = "i18n/"]
struct Texts;

/// Language chosen in the settings. Saved as `system` or as the name of its folder in `i18n/`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Language {
    /// The one of the desktop (English if there is no translation).
    #[default]
    System,
    Chosen(LanguageIdentifier),
}

impl From<String> for Language {
    /// A language no longer in `i18n/`, or anything else, is like `System`.
    fn from(saved: String) -> Self {
        Self::all().find(|l| String::from(l.clone()) == saved).unwrap_or_default()
    }
}

impl From<Language> for String {
    fn from(language: Language) -> Self {
        match language {
            Language::System => "system".into(),
            Language::Chosen(tag) => tag.to_string(),
        }
    }
}

impl Language {
    /// All the choices: the desktop's one, then the languages found in `i18n/`.
    pub fn all() -> impl Iterator<Item = Language> {
        std::iter::once(Self::System).chain(TRANSLATIONS.iter().map(|(tag, _)| Self::Chosen(tag.clone())))
    }

    /// Each language is written in itself, so it can be found whatever the current one is.
    pub fn label(&self) -> String {
        match self {
            Self::System => crate::tr!("settings-language-system"),
            Self::Chosen(tag) => {
                TRANSLATIONS.iter().find(|(t, _)| t == tag).map_or_else(|| tag.to_string(), |(_, name)| name.clone())
            }
        }
    }

    fn requested(&self) -> Vec<LanguageIdentifier> {
        match self {
            Self::System => DesktopLanguageRequester::requested_languages(),
            Self::Chosen(tag) => vec![tag.clone()],
        }
    }
}

/// The languages in `i18n/`, each with its own name (`language-name` in its file), by name.
static TRANSLATIONS: LazyLock<Vec<(LanguageIdentifier, String)>> = LazyLock::new(|| {
    let loader = fluent_language_loader!();
    let tags = loader.available_languages(&Texts).unwrap_or_else(|e| {
        eprintln!("languages: {e}");
        Vec::new()
    });
    let mut found: Vec<_> = tags
        .into_iter()
        .map(|tag| {
            load(&loader, std::slice::from_ref(&tag));
            let name = i18n_embed_fl::fl!(loader, "language-name");
            (tag, name)
        })
        .collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
});

/// The texts in use: English until `select` is called.
pub static LOADER: LazyLock<FluentLanguageLoader> = LazyLock::new(|| {
    let loader = fluent_language_loader!();
    load(&loader, &[]);
    loader
});

/// Text of a message in the current language.
#[macro_export]
macro_rules! tr {
    ($($message:tt)*) => {
        i18n_embed_fl::fl!($crate::i18n::LOADER, $($message)*)
    };
}

/// `value` with `digits` decimals and the decimal separator of the current language.
pub fn decimal(value: f64, digits: usize) -> String {
    format!("{value:.digits$}").replace('.', &crate::tr!("decimal-separator"))
}

/// Switches the interface to `language`, immediately.
pub fn select(language: &Language) {
    load(&LOADER, &language.requested());
}

fn load(loader: &FluentLanguageLoader, requested: &[LanguageIdentifier]) {
    if let Err(e) = i18n_embed::select(loader, &Texts, requested) {
        eprintln!("language: {e}");
    }
    // no invisible direction marks around the values: egui would draw them as boxes
    // (to be set again after every load)
    loader.set_use_isolating(false);
}

/// For the tests that check Italian texts. Loaded once, so tests running in parallel
/// never see a language being changed under them.
#[cfg(test)]
pub fn select_italian_for_tests() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| select(&Language::from("it".to_owned())));
}

#[cfg(test)]
mod test {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn loader(tag: &str) -> FluentLanguageLoader {
        let loader = fluent_language_loader!();
        load(&loader, &[tag.parse().unwrap()]);
        loader
    }

    /// Every language has exactly the messages of the English file, all readable.
    #[test]
    fn same_messages_in_every_language() {
        let ids = |tag: &str| {
            let text = Texts::get(&format!("{tag}/gyrex.ftl")).unwrap();
            let text = String::from_utf8(text.data.into_owned()).unwrap();
            let written: Vec<String> = text
                .lines()
                .filter(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()))
                .map(|l| l.split('=').next().unwrap().trim().to_owned())
                .collect();
            let read: BTreeSet<String> =
                loader(tag).with_message_iter(&tag.parse().unwrap(), |m| m.map(|m| m.id.name.to_owned()).collect());
            assert_eq!(written.len(), read.len(), "{tag}: repeated or unreadable messages");
            assert_eq!(written.into_iter().collect::<BTreeSet<_>>(), read, "{tag}");
            read
        };
        let english = ids("en");
        assert!(!english.is_empty());
        for language in loader("en").available_languages(&Texts).unwrap() {
            assert_eq!(ids(&language.to_string()), english, "{language}");
        }
    }

    /// The `{ $name }` arguments of a message are the English ones: the compiler checks them
    /// only against the English file.
    #[test]
    fn same_arguments_in_every_language() {
        let arguments = |tag: &str| {
            let text = Texts::get(&format!("{tag}/gyrex.ftl")).unwrap();
            let text = String::from_utf8(text.data.into_owned()).unwrap();
            let mut messages: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
            let mut id = String::new();
            for line in text.lines().filter(|l| !l.starts_with('#')) {
                if line.starts_with(|c: char| c.is_ascii_alphabetic()) {
                    id = line.split('=').next().unwrap().trim().to_owned();
                    messages.entry(id.clone()).or_default();
                }
                for after in line.split('$').skip(1) {
                    let name = after.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
                    messages.get_mut(&id).expect("argument outside a message").insert(name);
                }
            }
            messages
        };
        let english = arguments("en");
        for language in loader("en").available_languages(&Texts).unwrap() {
            for (id, names) in arguments(&language.to_string()) {
                assert_eq!(Some(&names), english.get(&id), "{language}: {id}");
            }
        }
    }

    /// Every folder of `i18n/` is a choice, with its own name.
    #[test]
    fn languages_found_by_themselves() {
        let folders: BTreeSet<_> = Texts::iter().filter_map(|f| Some(f.split_once('/')?.0.to_owned())).collect();
        let choices: Vec<_> = Language::all().collect();
        assert_eq!(choices[0], Language::System);
        assert_eq!(choices[1..].iter().cloned().map(String::from).collect::<BTreeSet<_>>(), folders);
        let names: Vec<_> = choices[1..].iter().map(Language::label).collect();
        assert!(names.contains(&"English".to_owned()) && names.contains(&"Italiano".to_owned()), "{names:?}");
        assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len(), "repeated names: {names:?}");
    }

    /// Every choice is read back as it was saved.
    #[test]
    fn saved_language() {
        for language in Language::all() {
            let saved = serde_json::to_string(&language).unwrap();
            assert_eq!(serde_json::from_str::<Language>(&saved).unwrap(), language, "{saved}");
        }
        assert_eq!(serde_json::to_string(&Language::System).unwrap(), "\"system\"");
        assert_eq!(serde_json::from_str::<Language>("\"unknown\"").unwrap(), Language::System);
    }

    /// Regional variants find their language; the ones without a translation get English.
    #[test]
    fn choice_of_the_language() {
        for (tag, text) in [("it", "Esci"), ("it-IT", "Esci"), ("en-US", "Quit"), ("ja-JP", "Quit")] {
            assert_eq!(loader(tag).get("menu-file-quit"), text, "{tag}");
        }
    }
}
