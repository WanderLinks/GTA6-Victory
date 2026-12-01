//! Native localization support for the launcher.
//!
//! This crate is a thin language layer: it loads user-facing strings from
//! external TOML files, merges them along a fallback chain and lets the active
//! language be changed at runtime. It does not render text itself — the GPU
//! menu's GDI canvas already handles Unicode — and it does not bundle fonts.
//!
//! # External files
//!
//! Locale files are plain TOML, one per language (`zh-CN.toml`, `en.toml`,
//! ...), searched in several roots. Keys are dotted and the English sentence is
//! used as the key, so a missing translation simply reads as English:
//!
//! ```toml
//! "Start Game" = "开始游戏"
//! [settings]
//! language = "界面语言"
//! ```
//!
//! A language's display name for the selection menu lives under `_meta`:
//!
//! ```toml
//! [_meta]
//! language_name = "简体中文"
//! ```

use std::sync::OnceLock;

use loader::Localizer;
use locale::Locale;

pub mod catalog;
pub mod loader;
pub mod locale;
pub mod switchable;

pub use loader::{
    AvailableLocale, I18n, discover_locales, effective_locale, language_choice,
    save_language_choice, system_locale,
};
pub use switchable::Switchable;

/// The process-wide localizer. Installed once at startup; the reference itself
/// never changes, while a [`Switchable`] behind it swaps languages at runtime.
static LOCALIZER: OnceLock<Box<dyn Localizer>> = OnceLock::new();

/// Loads the locale chosen by the current language setting. The choice is
/// `"auto"` (follow the OS) unless overridden by a saved setting or an
/// environment variable.
pub fn init() -> anyhow::Result<Switchable> {
    let locale = effective_locale(&language_choice());
    Ok(Switchable::new(I18n::load(locale)?))
}

/// Installs the process-wide localizer used by [`t`] and [`t_args`].
pub fn install(localizer: Box<dyn Localizer>) {
    let _ = LOCALIZER.set(localizer);
}

/// The installed localizer, or an English no-op when none was installed.
pub fn localizer() -> &'static dyn Localizer {
    LOCALIZER
        .get()
        .map(|boxed| boxed.as_ref())
        .unwrap_or(&NoopLocalizer)
}

/// Translates `key` through the installed localizer.
pub fn t(key: &str) -> String {
    localizer().get(key).into_owned()
}

/// Translates `key` and substitutes the given named arguments.
pub fn t_args(key: &str, args: &[(&str, &str)]) -> String {
    localizer().get_args(key, args)
}

/// Translates `key`, substitutes the named arguments, and renders the English
/// `fallback` template when no entry exists. The lookup used by the menu for
/// messages that carry values: the English template stays in the code as the
/// guaranteed fallback, and a translation only needs to override the template.
pub fn t_args_or(key: &str, args: &[(&str, &str)], fallback: &str) -> String {
    let template = match localizer().try_get(key) {
        Some(text) => text.into_owned(),
        None => fallback.to_owned(),
    };
    catalog::render(&template, args)
}

/// Translates `key`, returning the English `fallback` when no entry exists.
/// This is the lookup used by the menu: the English source stays in the code
/// as the guaranteed fallback, and a translation only needs to override it.
pub fn t_or(key: &str, fallback: &str) -> String {
    match localizer().try_get(key) {
        Some(text) => text.into_owned(),
        None => fallback.to_owned(),
    }
}

/// The active locale, even before a real localizer is installed.
pub fn active_locale() -> Locale {
    localizer().locale()
}

/// A localizer that returns every key unchanged. Used only when the program
/// reaches a translation call before [`install`] has run.
struct NoopLocalizer;

impl Localizer for NoopLocalizer {
    fn locale(&self) -> Locale {
        Locale::Builtin(locale::Builtin::English)
    }

    fn try_get(&self, _key: &str) -> Option<std::borrow::Cow<'_, str>> {
        None
    }

    fn get_args(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }

    fn is_rtl(&self) -> bool {
        false
    }
}
