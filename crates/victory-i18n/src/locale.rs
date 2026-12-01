//! Locale identifiers, the built-in set and fallback rules.
//!
//! A locale is identified by a normalized BCP-47 code such as `"zh-CN"`, which
//! is also the base name of its locale file (`zh-CN.toml`). A small set of
//! locales is maintained in the tree; any other code is accepted as an external
//! patch locale without a code change.

use std::fmt;
use std::str::FromStr;

/// Returned when an empty or otherwise invalid locale code is given where a
/// BCP-47 code is required.
#[derive(Debug, Clone, thiserror::Error)]
#[error("a locale code must use non-empty BCP-47 subtags made of letters and digits joined by '-'")]
pub struct EmptyLocaleError;

/// The locales maintained inside the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Builtin {
    /// `en`
    English,
    /// `zh-CN`
    SimplifiedChinese,
    /// `zh-TW`
    TraditionalChinese,
    /// `ja`
    Japanese,
    /// `ko`
    Korean,
    /// `fr-FR`
    French,
    /// `ru-RU`
    Russian,
}

impl Builtin {
    /// Every built-in locale, in display order.
    pub const ALL: [Builtin; 7] = [
        Builtin::English,
        Builtin::SimplifiedChinese,
        Builtin::TraditionalChinese,
        Builtin::Japanese,
        Builtin::Korean,
        Builtin::French,
        Builtin::Russian,
    ];

    /// The BCP-47 code, also the locale file's base name.
    pub const fn code(self) -> &'static str {
        match self {
            Builtin::English => "en",
            Builtin::SimplifiedChinese => "zh-CN",
            Builtin::TraditionalChinese => "zh-TW",
            Builtin::Japanese => "ja",
            Builtin::Korean => "ko",
            Builtin::French => "fr-FR",
            Builtin::Russian => "ru-RU",
        }
    }

    /// The language's own name, suitable for a language-selection menu.
    pub const fn display_name(self) -> &'static str {
        match self {
            Builtin::English => "English",
            Builtin::SimplifiedChinese => "简体中文",
            Builtin::TraditionalChinese => "繁體中文",
            Builtin::Japanese => "日本語",
            Builtin::Korean => "한국어",
            Builtin::French => "Français",
            Builtin::Russian => "Русский",
        }
    }

    /// The locale handle for this built-in.
    pub const fn locale(self) -> Locale {
        Locale::Builtin(self)
    }
}

/// A locale the program can render into: either a built-in one or a
/// user-supplied code loaded from an external patch file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Locale {
    /// Maintained inside the repository.
    Builtin(Builtin),
    /// Any other normalized BCP-47 code from an external patch.
    Custom(String),
}

impl Locale {
    /// The normalized BCP-47 code.
    pub fn code(&self) -> &str {
        match self {
            Locale::Builtin(builtin) => builtin.code(),
            Locale::Custom(code) => code.as_str(),
        }
    }

    /// The primary language subtag (before any `-`), e.g. `"zh"` for `zh-CN`.
    pub fn language(&self) -> &str {
        self.code().split('-').next().unwrap_or(self.code())
    }

    /// The locale file name relative to a locale directory.
    pub fn file_name(&self) -> String {
        format!("{}.toml", self.code())
    }

    /// Whether text in this locale is laid out right-to-left. The built-in
    /// set is all left-to-right; this keeps the interface correct for patch
    /// locales such as Arabic, Hebrew, Persian or Urdu.
    pub fn is_rtl(&self) -> bool {
        matches!(self.language(), "ar" | "he" | "fa" | "ur")
    }

    /// Locales to merge when loading, most specific first.
    ///
    /// The chain is the locale itself, its bare language subtag (so a file
    /// named `fr.toml` can cover `fr-FR`), and finally English as the
    /// guaranteed source of last resort.
    pub fn fallback_chain(&self) -> Vec<Locale> {
        let mut chain = vec![self.clone()];
        if let Some((language, _)) = self.code().split_once('-')
            && let Ok(base) = Locale::from_str(language)
            && !chain.contains(&base)
        {
            chain.push(base);
        }
        let english = Locale::Builtin(Builtin::English);
        if !chain.contains(&english) {
            chain.push(english);
        }
        chain
    }
}

impl FromStr for Locale {
    type Err = EmptyLocaleError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        let normalized = normalize(raw).ok_or(EmptyLocaleError)?;
        if let Some(builtin) = Builtin::ALL.iter().find(|b| b.code() == normalized) {
            return Ok(Locale::Builtin(*builtin));
        }
        Ok(Locale::Custom(normalized))
    }
}

impl fmt::Display for Locale {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Normalizes a user-supplied code: trimmed, every subtag retained with the
/// conventional BCP-47 casing (lowercase language, title-case script,
/// uppercase region).
///
/// Returns `None` for an empty code or any subtag that is empty or not made
/// solely of ASCII letters and digits. Restricting the token set also rejects
/// path separators (`/`, `\`), dots and `..`, so a parsed code can never name
/// a path outside the locale directory.
fn normalize(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut pieces: Vec<&str> = Vec::new();
    for piece in trimmed.split('-') {
        if piece.is_empty() || !piece.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return None;
        }
        pieces.push(piece);
    }
    let mut out = String::new();
    for (index, piece) in pieces.iter().enumerate() {
        if index > 0 {
            out.push('-');
        }
        out.push_str(&canonical_subtag(piece, index));
    }
    Some(out)
}

/// Applies the conventional BCP-47 casing for a subtag given its position:
/// the first subtag is the language, a four-letter one is a script, and a
/// two-letter or three-digit one is a region.
fn canonical_subtag(piece: &str, index: usize) -> String {
    if index == 0 {
        piece.to_lowercase()
    } else if piece.len() == 4 {
        title_case(piece)
    } else if (piece.len() == 2 && piece.bytes().all(|b| b.is_ascii_alphabetic()))
        || (piece.len() == 3 && piece.bytes().all(|b| b.is_ascii_digit()))
    {
        piece.to_uppercase()
    } else {
        piece.to_lowercase()
    }
}

/// Title-cases an ASCII token: first letter uppercase, the rest lowercase.
fn title_case(piece: &str) -> String {
    let lower = piece.to_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_normalizes_builtin_codes() {
        assert_eq!(
            Locale::from_str("zh-cn").unwrap(),
            Locale::Builtin(Builtin::SimplifiedChinese)
        );
        assert_eq!(
            Locale::from_str(" ZH-TW ").unwrap(),
            Locale::Builtin(Builtin::TraditionalChinese)
        );
        assert_eq!(
            Locale::from_str("fr-fr").unwrap(),
            Locale::Builtin(Builtin::French)
        );
        assert_eq!(
            Locale::from_str("en").unwrap(),
            Locale::Builtin(Builtin::English)
        );
    }

    #[test]
    fn custom_locales_keep_their_normalized_code() {
        let de = Locale::from_str("de-de").unwrap();
        assert_eq!(de, Locale::Custom("de-DE".to_owned()));
        assert_eq!(de.code(), "de-DE");
        assert_eq!(de.language(), "de");
    }

    #[test]
    fn empty_code_is_rejected() {
        assert!(Locale::from_str("   ").is_err());
    }

    #[test]
    fn fallback_chain_ends_in_english_without_duplicates() {
        let chain = Locale::from_str("zh-CN").unwrap().fallback_chain();
        assert_eq!(
            chain,
            vec![
                Locale::Builtin(Builtin::SimplifiedChinese),
                Locale::Custom("zh".to_owned()),
                Locale::Builtin(Builtin::English),
            ]
        );
        // English itself does not repeat.
        assert_eq!(
            Locale::Builtin(Builtin::English).fallback_chain(),
            vec![Locale::Builtin(Builtin::English)]
        );
        // A single-subtag locale skips the bare-language step.
        let ja = Locale::Builtin(Builtin::Japanese).fallback_chain();
        assert_eq!(
            ja,
            vec![
                Locale::Builtin(Builtin::Japanese),
                Locale::Builtin(Builtin::English)
            ]
        );
    }

    #[test]
    fn file_names_use_the_toml_extension() {
        assert_eq!(
            Locale::Builtin(Builtin::SimplifiedChinese).file_name(),
            "zh-CN.toml"
        );
    }

    #[test]
    fn rtl_is_detected_for_patch_locales() {
        assert!(Locale::from_str("ar-SA").unwrap().is_rtl());
        assert!(!Locale::Builtin(Builtin::English).is_rtl());
    }

    #[test]
    fn path_separators_and_invalid_subtags_are_rejected() {
        // Path traversal and separators must never produce a locale.
        for bad in [
            "../outside",
            "..",
            "a/b",
            r"a\b",
            "zh.CN",
            "zh--CN",
            "zh/-cn",
            "a b",
        ] {
            assert!(Locale::from_str(bad).is_err(), "should reject {bad:?}");
        }
    }

    #[test]
    fn language_script_region_round_trips_with_bcp47_casing() {
        // Every subtag is retained and canonicalized, so the file name matches.
        for input in ["zh-Hant-TW", "zh-hant-tw", "ZH-HANT-TW"] {
            let locale = Locale::from_str(input).unwrap();
            assert_eq!(locale.code(), "zh-Hant-TW");
            assert_eq!(locale.file_name(), "zh-Hant-TW.toml");
        }
        // A numeric region is uppercased as well.
        let es = Locale::from_str("es-419").unwrap();
        assert_eq!(es.code(), "es-419");
    }
}
