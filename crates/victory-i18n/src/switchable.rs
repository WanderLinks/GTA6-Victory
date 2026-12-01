//! A process-wide localizer whose active locale can be replaced at runtime.
//!
//! The process global is installed once through a `OnceLock` and cannot be
//! swapped, so runtime language switching is handled here instead. The current
//! [`I18n`] is held behind a reader-writer lock: rendering only takes a read
//! lock, while [`Switchable::switch`] takes a write lock, loads the new merged
//! catalog and replaces it as one step. A rendering thread never observes a
//! half-updated locale, and the global handle never changes.

use std::borrow::Cow;
use std::sync::RwLock;

use anyhow::Result;

use crate::loader::{I18n, Localizer};
use crate::locale::Locale;

/// A [`Localizer`] whose active language can be changed while the program runs.
pub struct Switchable {
    current: RwLock<I18n>,
}

impl Switchable {
    /// Wraps `initial` as the starting locale.
    pub fn new(initial: I18n) -> Self {
        Switchable {
            current: RwLock::new(initial),
        }
    }

    /// Loads `locale` and replaces the active catalog in one write-locked step,
    /// returning the new locale's code.
    pub fn switch(&self, locale: Locale) -> Result<String> {
        let loaded = I18n::load(locale)?;
        let code = loaded.locale().code().to_owned();
        *self.current.write().expect("switchable write lock") = loaded;
        Ok(code)
    }
}

impl Localizer for Switchable {
    fn locale(&self) -> Locale {
        self.current
            .read()
            .expect("switchable locale lock")
            .locale()
    }

    fn try_get(&self, key: &str) -> Option<Cow<'_, str>> {
        let guard = self.current.read().expect("switchable read lock");
        guard.try_get(key).map(|c| Cow::Owned(c.into_owned()))
    }

    fn get_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.current
            .read()
            .expect("switchable args lock")
            .get_args(key, args)
    }

    fn is_rtl(&self) -> bool {
        self.current.read().expect("switchable rtl lock").is_rtl()
    }

    fn switch_locale(&self, locale: &Locale) -> bool {
        self.switch(locale.clone()).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(root: &std::path::Path, name: &str, contents: &str) {
        std::fs::create_dir_all(root).unwrap();
        std::fs::write(root.join(name), contents).unwrap();
    }

    #[test]
    fn switches_the_active_locale() {
        let tmp = tempfile::tempdir().unwrap();
        let locales = tmp.path().join("locales");
        write_file(&locales, "en.toml", "\"greet\" = \"Hello\"\n");
        write_file(&locales, "zh-CN.toml", "\"greet\" = \"你好\"\n");

        // This is the only test in the crate that sets VICTORY_LOCALE_DIR, so it
        // has no parallel competitor. The previous value is restored afterwards.
        let old_dir = std::env::var_os("VICTORY_LOCALE_DIR");
        unsafe { std::env::set_var("VICTORY_LOCALE_DIR", &locales) };

        let start = I18n::load(Locale::Builtin(crate::locale::Builtin::English)).unwrap();
        let switchable = Switchable::new(start);
        assert_eq!(switchable.get("greet").as_ref(), "Hello");

        switchable
            .switch(Locale::Builtin(crate::locale::Builtin::SimplifiedChinese))
            .unwrap();
        assert_eq!(switchable.get("greet").as_ref(), "你好");
        assert_eq!(
            switchable.locale(),
            Locale::Builtin(crate::locale::Builtin::SimplifiedChinese)
        );

        match old_dir {
            Some(value) => unsafe { std::env::set_var("VICTORY_LOCALE_DIR", value) },
            None => unsafe { std::env::remove_var("VICTORY_LOCALE_DIR") },
        }
    }
}
