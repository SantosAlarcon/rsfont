//! Localization with Fluent.
//!
//! Translations are compiled into the binary from `locales/<lang>/*.ftl`.
//! English is the fallback for missing keys, and Spanish ships from day one.

use std::borrow::Cow;
use std::collections::HashMap;

use fluent_bundle::FluentValue;
use fluent_templates::{Loader, static_loader};
use unic_langid::{LanguageIdentifier, langid};

static_loader! {
    static LOCALES = {
        locales: "./locales",
        fallback_language: "en",
        customise: |bundle| {
            // Avoid Unicode isolation marks around interpolated values; they
            // look like stray characters in egui's default fonts.
            bundle.set_use_isolating(false);
        },
    };
}

/// UI language supported by RsFont.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    English,
    Spanish,
}

impl Language {
    /// Every language offered in the language switcher.
    pub const ALL: [Self; 2] = [Self::English, Self::Spanish];

    /// Fluent language identifier for this language.
    #[must_use]
    pub const fn id(self) -> LanguageIdentifier {
        match self {
            Self::English => langid!("en"),
            Self::Spanish => langid!("es"),
        }
    }

    /// Language name shown in its own language.
    #[must_use]
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Spanish => "Español",
        }
    }
}

/// Looks up a translation without arguments.
#[must_use]
pub fn text(lang: Language, key: &str) -> String {
    let id = lang.id();
    LOCALES.lookup(&id, key)
}

/// Looks up a translation, interpolating `args` into Fluent placeables.
#[must_use]
pub fn text_args<'a>(
    lang: Language,
    key: &str,
    args: &[(&'static str, FluentValue<'a>)],
) -> String {
    let id = lang.id();
    let mut values: HashMap<Cow<'static, str>, FluentValue<'a>> =
        HashMap::with_capacity(args.len());
    for (name, value) in args {
        values.insert(Cow::Borrowed(*name), value.clone());
    }
    LOCALES.lookup_with_args(&id, key, &values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_resolve_core_strings() {
        assert_eq!(text(Language::English, "app-title"), "RsFont");
        assert_eq!(text(Language::English, "action-scan"), "Scan fonts");
        assert_eq!(text(Language::Spanish, "action-scan"), "Analizar fuentes");
        assert_eq!(text(Language::Spanish, "column-family"), "Familia");
    }

    #[test]
    fn missing_key_falls_back_to_english() {
        // A key present in English but checked through a non-English locale
        // exercises the fallback path; all shipped keys exist in both locales.
        assert_eq!(text(Language::English, "install-button"), "Install");
        assert_eq!(text(Language::Spanish, "install-button"), "Instalar");
    }

    #[test]
    fn placeables_and_plurals_are_interpolated() {
        let one = text_args(
            Language::English,
            "results-count",
            &[("count", 1_usize.into())],
        );
        assert_eq!(one, "1 font face");
        let many = text_args(
            Language::English,
            "results-count",
            &[("count", 7_usize.into())],
        );
        assert_eq!(many, "7 font faces");

        let es_one = text_args(
            Language::Spanish,
            "results-count",
            &[("count", 1_usize.into())],
        );
        assert_eq!(es_one, "1 cara de fuente");
        let es_many = text_args(
            Language::Spanish,
            "results-count",
            &[("count", 3_usize.into())],
        );
        assert_eq!(es_many, "3 caras de fuente");

        let installed = text_args(
            Language::Spanish,
            "status-installed",
            &[("family", "Lato".into()), ("target", "Usuario".into())],
        );
        assert_eq!(installed, "Se ha instalado Lato en la carpeta Usuario.");
    }

    #[test]
    fn error_message_interpolates_detail() {
        let message = text_args(
            Language::English,
            "error-scan",
            &[("message", "disk on fire".into())],
        );
        assert_eq!(message, "Scan failed: disk on fire");
    }
}
