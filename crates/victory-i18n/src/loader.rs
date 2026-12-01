//! Locale directory discovery, fallback merging and the [`Localizer`] interface.
//!
//! Locale files are searched in three roots, in order of precedence:
//! 1. `VICTORY_LOCALE_DIR`, for a fully custom set of files;
//! 2. the `locales` folder beside the running executable, for shipped files;
//! 3. the user's `locales` folder under `VICTORY_HOME` (default
//!    `%LOCALAPPDATA%\victory`), for patch files added after installation.
//!
//! Within those roots the active locale's fallback chain (the locale, its bare
//! language, then English) is merged, most specific first. Earlier, more
//! specific entries always win; later files only fill missing keys.

use std::borrow::Cow;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::catalog::Catalog;
use crate::locale::{Builtin, Locale};

/// Renders the program's user-facing text in one active locale.
pub trait Localizer: Send + Sync {
    /// The active locale. Returned by value so a wrapper that swaps its inner
    /// localizer behind a lock does not have to hand out a borrow of the lock.
    fn locale(&self) -> Locale;

    /// The manually maintained translation for `key`, if present.
    fn try_get(&self, key: &str) -> Option<Cow<'_, str>>;

    /// The text for `key`, or the key itself when no translation exists.
    /// A missing key is returned rather than an error so the program never
    /// loses the message: callers pair it with an English fallback through
    /// [`crate::t_or`].
    fn get(&self, key: &str) -> Cow<'_, str> {
        match self.try_get(key) {
            Some(text) => text,
            None => Cow::Owned(key.to_owned()),
        }
    }

    /// The text for `key` with named arguments substituted.
    fn get_args(&self, key: &str, args: &[(&str, &str)]) -> String;

    /// Whether the active locale is laid out right-to-left.
    fn is_rtl(&self) -> bool;

    /// Changes the active language at runtime. Returns `false` for a localizer
    /// that cannot swap, so the caller can report it instead of assuming it
    /// applied. The default is unsupported; [`crate::Switchable`] overrides it.
    fn switch_locale(&self, _locale: &Locale) -> bool {
        false
    }
}

/// A loaded, merged localization set for one active locale.
#[derive(Debug)]
pub struct I18n {
    locale: Locale,
    catalog: Catalog,
}

impl I18n {
    /// Loads and merges every catalog for `locale` from the search roots.
    ///
    /// If no locale file exists at all, an empty catalog is returned and
    /// every lookup falls back to its key; this is never an error.
    pub fn load(locale: Locale) -> Result<Self> {
        Self::load_from_roots(locale, &locale_roots())
    }

    /// Loads and merges every catalog for `locale` from the given `roots`,
    /// searched in order. Split out so tests can pass controlled directories
    /// without mutating process-wide environment variables.
    pub(crate) fn load_from_roots(locale: Locale, roots: &[PathBuf]) -> Result<Self> {
        let chain = locale.fallback_chain();
        let mut merged: Option<Catalog> = None;

        for root in roots {
            for fallback in &chain {
                let path = root.join(fallback.file_name());
                match std::fs::read_to_string(&path) {
                    Ok(text) => {
                        let catalog = Catalog::parse(fallback.clone(), &text)
                            .with_context(|| format!("reading {}", path.display()))?;
                        match &mut merged {
                            Some(existing) => existing.fill_from(&catalog),
                            None => merged = Some(catalog),
                        }
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                    Err(err) => {
                        return Err(err).with_context(|| format!("reading {}", path.display()));
                    }
                }
            }
        }

        let catalog = merged.unwrap_or_else(|| Catalog::empty(locale.clone()));
        Ok(I18n { locale, catalog })
    }

    /// The manually maintained translation for `key`, if the merged catalog
    /// contains it. Returns `None` on a miss so callers can distinguish a
    /// real entry from the key fallback of [`Localizer::get`].
    pub fn lookup(&self, key: &str) -> Option<&str> {
        self.catalog.get(key)
    }
}

impl Localizer for I18n {
    fn locale(&self) -> Locale {
        self.locale.clone()
    }

    fn try_get(&self, key: &str) -> Option<Cow<'_, str>> {
        self.catalog.get(key).map(Cow::Borrowed)
    }

    fn get_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        match self.catalog.render_key(key, args) {
            Some(rendered) => rendered,
            None => key.to_owned(),
        }
    }

    fn is_rtl(&self) -> bool {
        self.locale.is_rtl()
    }
}

/// The locale search roots in order of precedence.
fn locale_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();

    if let Some(dir) = std::env::var_os("VICTORY_LOCALE_DIR").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(dir));
    }

    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        roots.push(parent.join("locales"));
    }

    roots.push(user_locale_root());
    roots
}

/// The user's patch locale root: `VICTORY_HOME/locales`, else
/// `%LOCALAPPDATA%\victory\locales`.
fn user_locale_root() -> PathBuf {
    let home = victory_core::config::home_override().or_else(|| {
        std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("victory"))
    });
    match home {
        Some(home) => home.join("locales"),
        None => PathBuf::from("locales"),
    }
}

/// The signed-in user's locale name from the OS, e.g. `"zh-CN"`.
#[cfg(windows)]
fn system_locale_name() -> Option<String> {
    /// LOCALE_NAME_MAX_LENGTH, including the terminating NUL.
    const MAX_NAME: usize = 85;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }
    let mut buf = [0u16; MAX_NAME];
    // SAFETY: a wide-char buffer of LOCALE_NAME_MAX_LENGTH, as the API takes.
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 1 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..(len as usize - 1)]))
}

/// The user's locale name on non-Windows platforms, from the `LC_ALL`/`LANG`
/// convention (encoding suffix stripped).
#[cfg(not(windows))]
fn system_locale_name() -> Option<String> {
    std::env::var("LC_ALL")
        .or_else(|| std::env::var("LANG"))
        .ok()
        .map(|raw| raw.split('.').next().unwrap_or("").trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// The locale the OS asks for, normalized; English when it cannot be read.
pub fn system_locale() -> Locale {
    system_locale_name()
        .and_then(|name| name.parse::<Locale>().ok())
        .unwrap_or(Locale::Builtin(Builtin::English))
}

/// Our home folder: `VICTORY_HOME`, else `%LOCALAPPDATA%\victory`.
fn home_root() -> Option<PathBuf> {
    victory_core::config::home_override().or_else(|| {
        std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("victory"))
    })
}

/// The file storing the language picked in the settings menu.
fn language_file() -> Option<PathBuf> {
    Some(home_root()?.join("ui-language.txt"))
}

/// The saved choice: `"auto"` or a locale code; `None` when no choice is saved.
fn saved_language_choice() -> Option<String> {
    let path = language_file()?;
    std::fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Persists the settings menu's language choice (`"auto"` or a locale code).
pub fn save_language_choice(choice: &str) -> Result<()> {
    let path = language_file().context("cannot determine a user directory; set VICTORY_HOME")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, format!("{}\r\n", choice.trim()))?;
    Ok(())
}

/// The current language choice: a saved one first, else the `VICTORY_LANG`
/// variable, else `"auto"`.
pub fn language_choice() -> String {
    if let Some(saved) = saved_language_choice() {
        return saved;
    }
    std::env::var("VICTORY_LANG")
        .or_else(|_| std::env::var("LANG"))
        .ok()
        .map(|raw| raw.split('.').next().unwrap_or("").trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "auto".to_owned())
}

/// The actual locale a choice resolves to: `"auto"` follows the OS; any other
/// value is parsed as a locale code.
pub fn effective_locale(choice: &str) -> Locale {
    if choice == "auto" {
        return system_locale();
    }
    choice
        .parse::<Locale>()
        .unwrap_or(Locale::Builtin(Builtin::English))
}

/// One language the settings menu can offer, discovered from a locale file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableLocale {
    /// Normalized BCP-47 code, also the locale file's base name.
    pub code: String,
    /// The language's own name shown in the selection row.
    pub display_name: String,
}

/// Lists every language available from the locale search roots.
///
/// Each `.toml` file contributes one language. Its display name is read from
/// the `_meta.language_name` key and falls back to the file's own code when
/// that key is absent. Roots keep their precedence (the first file for a code
/// wins) and built-in languages keep their maintained order, with any extra
/// patch languages appended by code. Dropping a new `.toml` into a locale
/// directory therefore makes it selectable without touching code or rebuilding.
pub fn discover_locales() -> Vec<AvailableLocale> {
    discover_in_roots(&locale_roots())
}

/// Scans the given roots in order; the first file for a code wins, since the
/// roots are already in precedence order.
fn discover_in_roots(roots: &[PathBuf]) -> Vec<AvailableLocale> {
    let mut found: Vec<AvailableLocale> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(locale) = stem.parse::<Locale>() else {
                continue;
            };
            let code = locale.code().to_owned();
            if found.iter().any(|l| l.code == code) {
                continue;
            }
            let display_name = read_language_name(&path).unwrap_or_else(|| code.clone());
            found.push(AvailableLocale { code, display_name });
        }
    }
    sort_choices(&mut found);
    found
}

/// Reads the `_meta.language_name` value from a locale file, if present.
fn read_language_name(path: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    let table: toml::Table = toml::from_str(&text).ok()?;
    table
        .get("_meta")?
        .get("language_name")?
        .as_str()
        .map(str::to_owned)
}

/// Orders built-in languages by their maintained list, then any patch
/// languages alphabetically by code.
fn sort_choices(choices: &mut [AvailableLocale]) {
    fn builtin_index(code: &str) -> Option<usize> {
        Builtin::ALL.iter().position(|b| b.code() == code)
    }
    choices.sort_by(
        |a, b| match (builtin_index(&a.code), builtin_index(&b.code)) {
            (Some(i), Some(j)) => i.cmp(&j),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.code.cmp(&b.code),
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(root: &std::path::Path, name: &str, contents: &str) {
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(root.join(name), contents).unwrap();
    }

    #[test]
    fn missing_files_fall_back_to_the_key() {
        let i18n = I18n::load(Locale::Builtin(Builtin::English)).unwrap();
        assert_eq!(
            i18n.get("anything"),
            Cow::<str>::Owned("anything".to_owned())
        );
    }

    #[test]
    fn specific_locale_overrides_english_fallback() {
        let tmp = tempfile::tempdir().unwrap();
        let locales = tmp.path().join("locales");
        write_file(&locales, "en.toml", "\"greet\" = \"Hello\"\n");
        write_file(&locales, "zh-CN.toml", "\"greet\" = \"你好\"\n");

        let i18n = I18n::load_from_roots(
            Locale::Builtin(Builtin::SimplifiedChinese),
            std::slice::from_ref(&locales),
        )
        .unwrap();

        assert_eq!(i18n.get("greet"), Cow::Borrowed("你好"));
    }

    #[test]
    fn fallback_chain_fills_missing_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let locales = tmp.path().join("locales");
        write_file(&locales, "en.toml", "\"a\" = \"A\"\n\"b\" = \"B\"\n");
        write_file(&locales, "zh-CN.toml", "\"a\" = \"甲\"\n");

        let i18n = I18n::load_from_roots(
            Locale::Builtin(Builtin::SimplifiedChinese),
            std::slice::from_ref(&locales),
        )
        .unwrap();

        assert_eq!(i18n.get("a"), Cow::Borrowed("甲"));
        assert_eq!(i18n.get("b"), Cow::Borrowed("B"));
    }

    #[test]
    fn arguments_are_substituted_through_the_localizer() {
        let tmp = tempfile::tempdir().unwrap();
        let locales = tmp.path().join("locales");
        write_file(&locales, "en.toml", "\"count\" = \"{n} items\"\n");

        let i18n = I18n::load_from_roots(
            Locale::Builtin(Builtin::English),
            std::slice::from_ref(&locales),
        )
        .unwrap();

        assert_eq!(i18n.get_args("count", &[("n", "7")]), "7 items");
    }

    #[test]
    fn discover_reads_meta_name_and_falls_back_to_code() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        write_file(
            &root,
            "zh-CN.toml",
            "[_meta]\nlanguage_name = \"简体中文\"\n",
        );
        // No _meta: the code itself is shown.
        write_file(&root, "fr-FR.toml", "\"greet\" = \"Bonjour\"\n");
        // Non-TOML files are ignored.
        write_file(&root, "notes.txt", "ignore me");

        let found = discover_in_roots(std::slice::from_ref(&root));
        let by_code = |code: &str| found.iter().find(|l| l.code == code).unwrap();
        assert_eq!(by_code("zh-CN").display_name, "简体中文");
        assert_eq!(by_code("fr-FR").display_name, "fr-FR");
        assert!(!found.iter().any(|l| l.code == "notes"));
    }

    #[test]
    fn discover_first_root_wins_for_duplicate_code() {
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        write_file(&first, "de-DE.toml", "[_meta]\nlanguage_name = \"Erste\"\n");
        write_file(
            &second,
            "de-DE.toml",
            "[_meta]\nlanguage_name = \"Zweite\"\n",
        );

        let found = discover_in_roots(&[first, second]);
        assert_eq!(found.iter().filter(|l| l.code == "de-DE").count(), 1);
        assert_eq!(
            found
                .iter()
                .find(|l| l.code == "de-DE")
                .unwrap()
                .display_name,
            "Erste"
        );
    }

    #[test]
    fn discover_orders_builtins_then_patches() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("locales");
        // A patch code and two built-ins, created out of order.
        write_file(
            &root,
            "de-DE.toml",
            "[_meta]\nlanguage_name = \"Deutsch\"\n",
        );
        write_file(&root, "zh-CN.toml", "[_meta]\nlanguage_name = \"中文\"\n");
        write_file(&root, "en.toml", "[_meta]\nlanguage_name = \"English\"\n");

        let found = discover_in_roots(std::slice::from_ref(&root));
        let codes: Vec<&str> = found.iter().map(|l| l.code.as_str()).collect();
        // Built-ins keep their maintained order (en before zh-CN), patch last.
        assert_eq!(codes, vec!["en", "zh-CN", "de-DE"]);
    }
}
