//! Reading a locale tag.

use icu_locale_core::Locale;

use crate::format::Direction;

/// Languages that are written right to left when the tag names no script.
const RIGHT_TO_LEFT_LANGUAGES: [&str; 18] = [
    "ar", "arc", "ckb", "dv", "fa", "he", "iw", "ks", "lrc", "mzn", "nqo", "pnb", "ps", "sd",
    "syr", "ug", "ur", "yi",
];

/// Scripts that are written right to left.
const RIGHT_TO_LEFT_SCRIPTS: [&str; 9] = [
    "Adlm", "Arab", "Hebr", "Mand", "Nkoo", "Rohg", "Samr", "Syrc", "Thaa",
];

/// Parses a BCP 47 tag.
///
/// A tag that cannot be parsed gives the unknown locale, `und`, so that formatting still produces text.
pub(crate) fn parse(tag: &str) -> Locale {
    Locale::try_from_str(tag).unwrap_or(Locale::UNKNOWN)
}

/// The direction text in `locale` is read in, or unknown when the tag names no language.
pub(crate) fn direction(locale: &Locale) -> Direction {
    if let Some(script) = locale.id.script {
        if RIGHT_TO_LEFT_SCRIPTS.contains(&script.as_str()) {
            return Direction::Rtl;
        }

        return Direction::Ltr;
    }

    if locale.id.language.is_unknown() {
        return Direction::Unknown;
    }

    if RIGHT_TO_LEFT_LANGUAGES.contains(&locale.id.language.as_str()) {
        return Direction::Rtl;
    }

    Direction::Ltr
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direction_by_script_and_language() {
        assert_eq!(direction(&parse("en-US")), Direction::Ltr);
        assert_eq!(direction(&parse("ar")), Direction::Rtl);
        assert_eq!(direction(&parse("pa-Arab")), Direction::Rtl);
        assert_eq!(direction(&parse("ar-Latn")), Direction::Ltr);
        assert_eq!(direction(&parse("und")), Direction::Unknown);
    }

    #[test]
    fn invalid_tag() {
        assert_eq!(parse("not a tag"), Locale::UNKNOWN);
    }
}
