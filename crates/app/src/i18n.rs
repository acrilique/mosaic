//! The texts are in `locales/<language>.yml`. English is the reference, and
//! what is shown where a translation is missing.

use std::borrow::Cow;

use intl_pluralrules::{PluralCategory, PluralRuleType, PluralRules};
use unic_langid::LanguageIdentifier;

/// `rust_i18n::t!`, as the type gpui's elements take.
macro_rules! tr {
    ($($args:tt)*) => {
        gpui_kit::SharedString::from(rust_i18n::t!($($args)*))
    };
}
pub(crate) use tr;

/// Follows the system's language. Without this call the texts are English,
/// which is what the tests rely on.
pub fn init() {
    let available = rust_i18n::available_locales!();
    if let Some(locale) = sys_locale::get_locales().find_map(|wanted| pick(&wanted, &available)) {
        rust_i18n::set_locale(&locale);
    }
}

fn language(locale: &str) -> &str {
    locale.split(['-', '_']).next().unwrap_or(locale)
}

/// The translation to use for a locale the system asked for: that very one,
/// else one for the same language (`ca` for `ca-ES`, `pt-BR` for `pt`).
fn pick(wanted: &str, available: &[Cow<'static, str>]) -> Option<String> {
    let exact = available.iter().find(|a| a.eq_ignore_ascii_case(wanted));
    let general = || {
        available
            .iter()
            .find(|a| a.eq_ignore_ascii_case(language(wanted)))
    };
    let related = || {
        available
            .iter()
            .find(|a| language(a).eq_ignore_ascii_case(language(wanted)))
    };
    exact
        .or_else(general)
        .or_else(related)
        .map(ToString::to_string)
}

/// For keys made up at run time; `None` if not even English has it.
pub fn lookup(key: &str) -> Option<String> {
    crate::_rust_i18n_try_translate(&rust_i18n::locale(), key).map(Cow::into_owned)
}

/// The text under `key` in the plural form the language uses for `n`, with
/// `%{n}` filled in.
pub fn plural(key: &str, n: u64) -> String {
    plural_in(&rust_i18n::locale(), key, n)
}

fn plural_in(locale: &str, key: &str, n: u64) -> String {
    let form = |category| crate::_rust_i18n_try_translate(locale, format!("{key}.{category}"));
    form(category(locale, n))
        .or_else(|| form("other"))
        .map_or_else(
            || key.to_owned(),
            |text| text.replace("%{n}", &n.to_string()),
        )
}

fn category(locale: &str, n: u64) -> &'static str {
    let rules = language(locale)
        .parse::<LanguageIdentifier>()
        .ok()
        .and_then(|language| PluralRules::create(language, PluralRuleType::CARDINAL).ok());
    match rules.and_then(|rules| rules.select(n).ok()) {
        Some(PluralCategory::ZERO) => "zero",
        Some(PluralCategory::ONE) => "one",
        Some(PluralCategory::TWO) => "two",
        Some(PluralCategory::FEW) => "few",
        Some(PluralCategory::MANY) => "many",
        Some(PluralCategory::OTHER) | None => "other",
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    const CATEGORIES: [&str; 6] = ["zero", "one", "two", "few", "many", "other"];

    fn messages(locale: &str) -> BTreeMap<String, String> {
        crate::_rust_i18n_backend()
            .messages_for_locale(locale)
            .expect("locale")
            .into_iter()
            .map(|(key, text)| (key.into_owned(), text.into_owned()))
            .collect()
    }

    fn placeholders(text: &str) -> BTreeSet<&str> {
        text.split("%{")
            .skip(1)
            .filter_map(|rest| rest.split_once('}'))
            .map(|(name, _)| name)
            .collect()
    }

    /// A plural key without its last part, with that part.
    fn plural_form(key: &str) -> Option<(&str, &str)> {
        key.rsplit_once('.')
            .filter(|(_, form)| CATEGORIES.contains(form))
    }

    #[test]
    fn translations_are_complete() {
        let english = messages("en");
        let plurals: BTreeSet<&str> = english
            .keys()
            .filter_map(|key| Some(plural_form(key)?.0))
            .collect();
        for locale in rust_i18n::available_locales!() {
            // The forms this language tells apart, found by trying numbers.
            let forms: BTreeSet<&str> = (0..200).map(|n| category(&locale, n)).collect();
            let mut expected: BTreeSet<String> = english
                .keys()
                .filter(|key| plural_form(key).is_none())
                .cloned()
                .collect();
            for plural in &plurals {
                expected.extend(forms.iter().map(|form| format!("{plural}.{form}")));
            }
            let translated = messages(&locale);
            let found: BTreeSet<String> = translated.keys().cloned().collect();
            let missing: Vec<_> = expected.difference(&found).collect();
            let unknown: Vec<_> = found.difference(&expected).collect();
            assert!(
                missing.is_empty() && unknown.is_empty(),
                "{locale}: missing {missing:?}, unknown {unknown:?}"
            );

            for (key, text) in &translated {
                let reference = match plural_form(key) {
                    Some((plural, _)) => &english[&format!("{plural}.other")],
                    None => &english[key],
                };
                assert_eq!(
                    placeholders(text),
                    placeholders(reference),
                    "{locale}: {key}"
                );
            }
        }
    }

    #[test]
    fn plurals_follow_the_language() {
        assert_eq!(plural_in("en", "count.pictures", 1), "1 picture");
        assert_eq!(plural_in("en", "count.pictures", 0), "0 pictures");
        assert_eq!(plural_in("ca", "count.folders", 1), "1 carpeta");
        assert_eq!(plural_in("ca-ES", "count.folders", 3), "3 carpetes");
    }

    #[test]
    fn picks_the_closest_translation() {
        let available = ["en".into(), "ca".into(), "pt-BR".into()];
        assert_eq!(pick("ca-ES", &available).as_deref(), Some("ca"));
        assert_eq!(pick("pt-BR", &available).as_deref(), Some("pt-BR"));
        assert_eq!(pick("pt", &available).as_deref(), Some("pt-BR"));
        assert_eq!(pick("fr-FR", &available), None);
    }
}
