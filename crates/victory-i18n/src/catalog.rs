//! One locale's message catalog and the placeholder renderer.
//!
//! A catalog is a flat map from a message key to its template. Templates use
//! `{name}` placeholders, substituted at render time; `{{` and `}}` are
//! literal braces. TOML is accepted in two equivalent shapes — quoted dotted
//! keys (`"play.start" = "..."`) or nested tables (`[play] start = "..."`) —
//! and is flattened to the same dotted key.

use std::collections::HashMap;

use thiserror::Error;

use crate::locale::Locale;

/// Anything that can go wrong while reading a locale file.
#[derive(Debug, Error)]
pub enum CatalogError {
    /// The TOML itself is malformed.
    #[error("parsing locale {locale}: {source}")]
    Toml {
        /// The locale being read.
        locale: Locale,
        /// The parser error.
        #[source]
        source: toml::de::Error,
    },
    /// A leaf entry is not a string.
    #[error("locale {locale}: entry at '{path}' is not a string")]
    NonString {
        /// The locale being read.
        locale: Locale,
        /// Dotted path of the offending entry.
        path: String,
    },
}

/// One locale's message catalog: a flat key to template map.
#[derive(Debug, Clone)]
pub struct Catalog {
    locale: Locale,
    messages: HashMap<String, String>,
}

impl Catalog {
    /// Parses a catalog from the TOML text of one locale file.
    pub fn parse(locale: Locale, text: &str) -> Result<Self, CatalogError> {
        let table: toml::Table = toml::from_str(text).map_err(|source| CatalogError::Toml {
            locale: locale.clone(),
            source,
        })?;
        let mut messages = HashMap::new();
        flatten(&locale, "", table, &mut messages)?;
        Ok(Catalog { locale, messages })
    }

    /// The locale this catalog belongs to.
    pub fn locale(&self) -> &Locale {
        &self.locale
    }

    /// The raw template for a key, if present.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.messages.get(key).map(String::as_str)
    }

    /// Consumes the catalog and returns the flat message map.
    pub fn into_messages(self) -> HashMap<String, String> {
        self.messages
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.messages.len()
    }

    /// Whether the catalog has no entries.
    pub fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    /// An empty catalog for a locale: every lookup falls back to the key.
    pub fn empty(locale: Locale) -> Self {
        Catalog {
            locale,
            messages: HashMap::new(),
        }
    }

    /// Renders the template for `key` with the given named arguments.
    pub fn render_key(&self, key: &str, args: &[(&str, &str)]) -> Option<String> {
        self.messages
            .get(key)
            .map(|template| render(template, args))
    }

    /// Fills every key missing from this catalog from `fallback`, without
    /// overwriting entries already present.
    pub fn fill_from(&mut self, fallback: &Catalog) {
        for (key, value) in &fallback.messages {
            self.messages
                .entry(key.clone())
                .or_insert_with(|| value.clone());
        }
    }
}

/// Recursively flattens a TOML table into dotted string keys.
fn flatten(
    locale: &Locale,
    prefix: &str,
    table: toml::Table,
    out: &mut HashMap<String, String>,
) -> Result<(), CatalogError> {
    for (key, value) in table {
        let path = if prefix.is_empty() {
            key
        } else {
            format!("{prefix}.{key}")
        };
        match value {
            toml::Value::String(template) => {
                out.insert(path, template);
            }
            toml::Value::Table(inner) => {
                flatten(locale, &path, inner, out)?;
            }
            _ => {
                return Err(CatalogError::NonString {
                    locale: locale.clone(),
                    path,
                });
            }
        }
    }
    Ok(())
}

/// Renders a template, substituting `{name}` with the matching argument.
///
/// A placeholder whose argument was not supplied is left intact so the gap is
/// visible; `{{` and `}}` produce a literal brace.
pub fn render(template: &str, args: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut chars = template.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        match ch {
            '{' => {
                if let Some(&(_, next)) = chars.peek()
                    && next == '{'
                {
                    out.push('{');
                    chars.next();
                    continue;
                }
                let mut name = String::new();
                let mut closed = false;
                for (_, c) in chars.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    name.push(c);
                }
                if closed {
                    match args.iter().find(|(k, _)| *k == name.as_str()) {
                        Some((_, value)) => out.push_str(value),
                        None => {
                            out.push('{');
                            out.push_str(&name);
                            out.push('}');
                        }
                    }
                } else {
                    out.push('{');
                    out.push_str(&name);
                }
            }
            '}' => {
                if let Some(&(_, next)) = chars.peek()
                    && next == '}'
                {
                    out.push('}');
                    chars.next();
                    continue;
                }
                out.push('}');
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locale() -> Locale {
        Locale::Builtin(crate::locale::Builtin::English)
    }

    #[test]
    fn parses_quoted_dotted_keys() {
        let text = "\"play.start\" = \"Starting\"\n\"play.ready\" = \"Ready {name}\"\n";
        let catalog = Catalog::parse(locale(), text).unwrap();
        assert_eq!(catalog.get("play.start"), Some("Starting"));
        assert_eq!(catalog.len(), 2);
    }

    #[test]
    fn parses_nested_tables_to_dotted_keys() {
        let text = "[play]\nstart = \"Starting\"\n";
        let catalog = Catalog::parse(locale(), text).unwrap();
        assert_eq!(catalog.get("play.start"), Some("Starting"));
    }

    #[test]
    fn non_string_leaves_are_rejected() {
        let text = "[play]\ncount = 3\n";
        let err = Catalog::parse(locale(), text).unwrap_err();
        assert!(matches!(err, CatalogError::NonString { .. }));
    }

    #[test]
    fn malformed_toml_is_reported() {
        assert!(matches!(
            Catalog::parse(locale(), "play = ").unwrap_err(),
            CatalogError::Toml { .. }
        ));
    }

    #[test]
    fn renders_arguments_and_keeps_missing_placeholders() {
        assert_eq!(render("Hello {name}", &[("name", "Sam")]), "Hello Sam");
        assert_eq!(render("Hello {name}", &[]), "Hello {name}");
        assert_eq!(render("{{braces}}", &[]), "{braces}");
        assert_eq!(render("a {x} b", &[("x", "X")]), "a X b");
    }

    #[test]
    fn render_key_uses_named_arguments() {
        let text = "\"greet\" = \"Hi {name}, {count} items\"\n";
        let catalog = Catalog::parse(locale(), text).unwrap();
        assert_eq!(
            catalog
                .render_key("greet", &[("name", "Bo"), ("count", "2")])
                .unwrap(),
            "Hi Bo, 2 items"
        );
    }

    #[test]
    fn fill_from_only_adds_missing_keys() {
        let mut primary = Catalog::parse(locale(), "\"a\" = \"A1\"\n").unwrap();
        let fallback = Catalog::parse(locale(), "\"a\" = \"A2\"\n\"b\" = \"B2\"\n").unwrap();
        primary.fill_from(&fallback);
        assert_eq!(primary.get("a"), Some("A1"));
        assert_eq!(primary.get("b"), Some("B2"));
    }
}
