//! The functions for numbers that carry a meaning: `:percent`, `:currency` and `:unit`.
//!
//! The number is rounded and its digits are written by the code in [`super::number`].
//! What goes around the digits (the percent sign, the currency symbol or name, the unit) comes from the locale data of `icu_experimental`.
//! That crate says its interface may change in any release, so this module is behind the `dimension` feature.

use fixed_decimal::{Decimal, Sign};
use icu_decimal::DecimalFormatter;
use icu_experimental::dimension::currency::CurrencyType;
use icu_experimental::dimension::percent::formatter::PercentFormatter;
use icu_experimental::dimension::percent::options::{Display, PercentFormatterOptions};
use icu_experimental::dimension::provider::currency::essentials::CurrencyEssentialsV1;
use icu_experimental::dimension::provider::currency::extended::CurrencyExtendedDataV1;
use icu_experimental::dimension::provider::currency::fractions::CurrencyFractionsV1;
use icu_experimental::dimension::provider::currency::no_currency::CurrencyPatternsNoCurrencyV1;
use icu_experimental::dimension::provider::currency::patterns::CurrencyPatternsDataV1;
use icu_experimental::dimension::provider::currency::symbols::CurrencySymbolsV1;
use icu_experimental::dimension::provider::units::categorized_display_names::{
    UnitsNamesAreaCoreV1, UnitsNamesAreaExtendedV1, UnitsNamesAreaOutlierV1,
    UnitsNamesDurationCoreV1, UnitsNamesDurationExtendedV1, UnitsNamesDurationOutlierV1,
    UnitsNamesLengthCoreV1, UnitsNamesLengthExtendedV1, UnitsNamesLengthOutlierV1,
    UnitsNamesMassCoreV1, UnitsNamesMassExtendedV1, UnitsNamesMassOutlierV1,
    UnitsNamesVolumeCoreV1, UnitsNamesVolumeExtendedV1, UnitsNamesVolumeOutlierV1,
};
use icu_experimental::provider::Baked;
use icu_locale_core::Locale;
use icu_locale_core::preferences::LocalePreferences;
use icu_plurals::PluralRules;
use icu_provider::prelude::*;

use crate::error::Mf2Error;
use crate::functions::number::{Kind, ResolvedNumber};
use crate::functions::{Mf2Context, Mf2Function, Options, ResolvedValue};

/// The `:percent` function.
///
/// It shows a fraction as a percentage, so 0.25 is `25%`, and in `.match` it chooses by the plural category of that percentage.
pub struct PercentFunction;

/// The `:currency` function.
///
/// It shows an amount of money, with the currency given by the `currency` option as a three-letter code such as `CAD`.
pub struct CurrencyFunction;

/// The `:unit` function, which is a draft in the specification.
///
/// It shows a measure, with the unit given by the `unit` option as a CLDR identifier such as `kilometer`.
/// Names are there for units of length, mass, volume, duration and area.
pub struct UnitFunction;

impl Mf2Function for PercentFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        Ok(Box::new(ResolvedNumber::resolve(
            Kind::Percent,
            operand,
            options,
            context,
        )?))
    }
}

impl Mf2Function for CurrencyFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        Ok(Box::new(ResolvedNumber::resolve(
            Kind::Currency,
            operand,
            options,
            context,
        )?))
    }
}

impl Mf2Function for UnitFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        Ok(Box::new(ResolvedNumber::resolve(
            Kind::Unit,
            operand,
            options,
            context,
        )?))
    }
}

/// The option names `:percent` understands.
pub(super) const PERCENT_OPTIONS: [&str; 9] = [
    "signDisplay",
    "useGrouping",
    "minimumFractionDigits",
    "maximumFractionDigits",
    "minimumSignificantDigits",
    "maximumSignificantDigits",
    "trailingZeroDisplay",
    "roundingPriority",
    "roundingMode",
];

/// The option names `:currency` understands.
pub(super) const CURRENCY_OPTIONS: [&str; 12] = [
    "currency",
    "currencySign",
    "currencyDisplay",
    "useGrouping",
    "minimumIntegerDigits",
    "fractionDigits",
    "minimumSignificantDigits",
    "maximumSignificantDigits",
    "trailingZeroDisplay",
    "roundingPriority",
    "roundingIncrement",
    "roundingMode",
];

/// The option names `:unit` understands.
pub(super) const UNIT_OPTIONS: [&str; 13] = [
    "unit",
    "usage",
    "unitDisplay",
    "signDisplay",
    "useGrouping",
    "minimumIntegerDigits",
    "minimumFractionDigits",
    "maximumFractionDigits",
    "minimumSignificantDigits",
    "maximumSignificantDigits",
    "roundingPriority",
    "roundingIncrement",
    "roundingMode",
];

/// Whether `name` is the option that says what a value of this kind is an amount of.
pub(super) fn is_identity(kind: Kind, name: &str) -> bool {
    matches!(
        (kind, name),
        (Kind::Currency, "currency") | (Kind::Unit, "unit")
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum CurrencyDisplay {
    NarrowSymbol,
    #[default]
    Symbol,
    Name,
    Code,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum UnitDisplay {
    #[default]
    Short,
    Narrow,
    Long,
}

/// The options that only `:currency` and `:unit` have.
#[derive(Debug, Clone, Default)]
pub(super) struct Settings {
    /// The currency as three capital letters.
    currency: Option<String>,
    /// The fraction digits asked for, or nothing for the number the currency uses.
    pub(super) fraction_digits: Option<i16>,
    is_accounting: bool,
    currency_display: CurrencyDisplay,
    /// The unit as a CLDR identifier.
    unit: Option<String>,
    unit_display: UnitDisplay,
}

impl Settings {
    /// Reads the option `name`, and returns whether its value can be used.
    ///
    /// A name that belongs to no function here is left alone.
    pub(super) fn read(&mut self, name: &str, text: &str) -> bool {
        match name {
            "currency" => {
                let is_code =
                    text.len() == 3 && text.bytes().all(|byte| byte.is_ascii_alphabetic());

                if is_code {
                    self.currency = Some(text.to_ascii_uppercase());
                }

                is_code
            }
            "currencySign" => {
                self.is_accounting = text == "accounting";

                matches!(text, "accounting" | "standard")
            }
            "currencyDisplay" => {
                let display = match text {
                    "narrowSymbol" => CurrencyDisplay::NarrowSymbol,
                    "symbol" => CurrencyDisplay::Symbol,
                    "name" => CurrencyDisplay::Name,
                    "code" => CurrencyDisplay::Code,
                    "never" => CurrencyDisplay::Never,
                    _ => return false,
                };

                self.currency_display = display;

                true
            }
            "unit" => {
                let is_identifier = !text.is_empty()
                    && text.split('-').all(|part| {
                        !part.is_empty()
                            && part
                                .bytes()
                                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
                    });

                if is_identifier {
                    self.unit = Some(text.to_owned());
                }

                is_identifier
            }
            "unitDisplay" => {
                let display = match text {
                    "short" => UnitDisplay::Short,
                    "narrow" => UnitDisplay::Narrow,
                    "long" => UnitDisplay::Long,
                    _ => return false,
                };

                self.unit_display = display;

                true
            }
            _ => true,
        }
    }

    /// What a value of this kind still needs to be told, if anything.
    pub(super) fn missing(&self, kind: Kind) -> Option<&'static str> {
        match kind {
            Kind::Currency if self.currency.is_none() => Some("currency"),
            Kind::Unit if self.unit.is_none() => Some("unit"),
            _ => None,
        }
    }

    fn currency_type(&self) -> Option<CurrencyType> {
        CurrencyType::try_from_str(self.currency.as_deref()?).ok()
    }

    /// The fraction digits an amount in the currency is written with: 2 for most, 0 for the yen.
    pub(super) fn currency_digits(&self) -> i16 {
        if let Some(digits) = self.fraction_digits {
            return digits;
        }

        // The data provider is named with its kind of data, so that the kind is not left to be worked out from the result.
        let fractions = DataProvider::<CurrencyFractionsV1>::load(&Baked, DataRequest::default());

        match (fractions, self.currency_type()) {
            (Ok(fractions), Some(currency)) => {
                i16::from(fractions.payload.get().resolve(currency).digits)
            }
            _ => 2,
        }
    }

    /// Writes an amount of money around the digits of `decimal`, which is already rounded.
    pub(super) fn format_currency(
        &self,
        locale: &Locale,
        formatter: &DecimalFormatter,
        decimal: &Decimal,
    ) -> Result<String, Mf2Error> {
        let Some(currency) = self.currency_type() else {
            return Err(failure("currency", "there is no currency"));
        };

        let code = currency.iso_code();
        let is_negative = decimal.sign() == Sign::Negative;
        let digits = formatter
            .format(&decimal.clone().with_sign(Sign::None))
            .to_string();

        // A pattern of its own for negative amounts already holds the sign, or the brackets of accounting.
        // Without one the sign goes around the whole amount, as in `-$5.00`.
        let around = |text: String, has_sign: bool| match is_negative && !has_sign {
            true => negative(formatter, &text),
            false => text,
        };

        if self.currency_display == CurrencyDisplay::Name {
            let names = load::<CurrencyExtendedDataV1>(locale, Some(code.as_str()))?;
            let patterns = load::<CurrencyPatternsDataV1>(locale, None)?
                .ok_or_else(|| failure("currency", "the locale has no currency patterns"))?;
            let rules = plural_rules(locale, "currency")?;
            let name = match &names {
                Some(names) => names.get().get(decimal.into(), &rules),
                None => code.as_str(),
            };
            let pattern = patterns.get().get(decimal.into(), &rules);

            return Ok(around(
                pattern.interpolate((digits.as_str(), name)).to_string(),
                false,
            ));
        }

        let symbol = match self.currency_display {
            CurrencyDisplay::Never => Some(String::new()),
            CurrencyDisplay::Code => None,
            CurrencyDisplay::NarrowSymbol => symbol(locale, currency, CurrencySymbolsV1::NARROW)?,
            _ => symbol(locale, currency, CurrencySymbolsV1::SHORT)?,
        };

        // A locale can say that a currency is written with no symbol at all.
        if symbol.as_deref() == Some("") {
            let patterns = load::<CurrencyPatternsNoCurrencyV1>(locale, None)?
                .ok_or_else(|| failure("currency", "the locale has no currency patterns"))?;
            let patterns = patterns.get();
            let own = match (is_negative, self.is_accounting) {
                (true, true) => patterns.get_negative_accounting(),
                (true, false) => patterns.get_negative(),
                (false, _) => None,
            };
            let pattern = own.unwrap_or(match self.is_accounting {
                true => patterns.get_positive_accounting(),
                false => patterns.get_positive(),
            });

            return Ok(around(
                pattern.interpolate((digits.as_str(), "")).to_string(),
                own.is_some(),
            ));
        }

        let essentials = load::<CurrencyEssentialsV1>(locale, None)?
            .ok_or_else(|| failure("currency", "the locale has no currency patterns"))?;
        let essentials = essentials.get();

        // A symbol that starts or ends with a letter, as a code always does, is kept apart from the digits by a space.
        let (text, starts_with_letter, ends_with_letter) = match &symbol {
            Some(symbol) => (
                symbol.as_str(),
                symbol.starts_with(char::is_alphabetic),
                symbol.ends_with(char::is_alphabetic),
            ),
            None => (code.as_str(), true, true),
        };

        let own = match (is_negative, self.is_accounting) {
            (true, true) => {
                essentials.get_negative_accounting(starts_with_letter, ends_with_letter)
            }
            (true, false) => essentials.get_negative(starts_with_letter, ends_with_letter),
            (false, _) => None,
        };
        let pattern = own.unwrap_or(match self.is_accounting {
            true => essentials.get_positive_accounting(starts_with_letter, ends_with_letter),
            false => essentials.get_positive(starts_with_letter, ends_with_letter),
        });

        Ok(around(
            pattern.interpolate((digits.as_str(), text)).to_string(),
            own.is_some(),
        ))
    }

    /// Writes a measure around the digits of `decimal`, which is already rounded and has its sign.
    pub(super) fn format_unit(
        &self,
        locale: &Locale,
        formatter: &DecimalFormatter,
        decimal: &Decimal,
    ) -> Result<String, Mf2Error> {
        let Some(unit) = self.unit.as_deref() else {
            return Err(failure("unit", "there is no unit"));
        };

        let width = match self.unit_display {
            UnitDisplay::Short => "short",
            UnitDisplay::Narrow => "narrow",
            UnitDisplay::Long => "long",
        };
        let attribute = format!("{width}-{unit}");
        let rules = plural_rules(locale, "unit")?;
        let digits = formatter.format(decimal).to_string();

        // The names are stored by kind of measure, and in three groups by how much the locale uses the unit.
        // A group that has no name for the locale answers with the one of a parent locale, down to the bare symbol.
        // So every group is asked, and the answer closest to the locale wins.
        let mut best: Option<(u8, String)> = None;

        macro_rules! consider {
            ($($marker:ty),* $(,)?) => {
                $(
                    if let Some((names, distance)) = load_ranked::<$marker>(locale, Some(&attribute))? {
                        let is_closer = match &best {
                            Some((closest, _)) => distance < *closest,
                            None => true,
                        };

                        if is_closer {
                            let pattern = names.get().get(decimal.into(), &rules);

                            best = Some((distance, pattern.interpolate([digits.as_str()]).to_string()));
                        }
                    }
                )*
            };
        }

        consider!(
            UnitsNamesLengthCoreV1,
            UnitsNamesLengthExtendedV1,
            UnitsNamesLengthOutlierV1,
            UnitsNamesMassCoreV1,
            UnitsNamesMassExtendedV1,
            UnitsNamesMassOutlierV1,
            UnitsNamesVolumeCoreV1,
            UnitsNamesVolumeExtendedV1,
            UnitsNamesVolumeOutlierV1,
            UnitsNamesDurationCoreV1,
            UnitsNamesDurationExtendedV1,
            UnitsNamesDurationOutlierV1,
            UnitsNamesAreaCoreV1,
            UnitsNamesAreaExtendedV1,
            UnitsNamesAreaOutlierV1,
        );

        if let Some((_, text)) = best {
            return Ok(text);
        }

        Err(Mf2Error::UnsupportedOperation {
            function: "unit".into(),
            message: format!("there is no name for the unit `{unit}`"),
        })
    }
}

/// Writes a percentage around the digits of `decimal`, which is already multiplied by 100 and rounded.
pub(super) fn format_percent(
    locale: &Locale,
    formatter: DecimalFormatter,
    decimal: &Decimal,
) -> Result<String, Mf2Error> {
    let mut options = PercentFormatterOptions::default();

    // The formatter writes a minus sign by itself, and a plus sign only when told to.
    if decimal.sign() == Sign::Positive {
        options.display = Display::ExplicitSign;
    }

    let percent =
        PercentFormatter::try_new_with_decimal_formatter(locale.into(), formatter, options)
            .map_err(|error| failure("percent", &error.to_string()))?;

    // It also writes the digits, and those must not bring a plus sign of their own.
    let digits = match decimal.sign() {
        Sign::Positive => decimal.clone().with_sign(Sign::None),
        _ => decimal.clone(),
    };

    Ok(percent.format(&digits).to_string())
}

/// Puts the locale's minus sign around `text`, where it puts it around a number.
fn negative(formatter: &DecimalFormatter, text: &str) -> String {
    let one = formatter.format(&Decimal::from(1)).to_string();
    let minus_one = formatter.format(&Decimal::from(-1)).to_string();

    match minus_one.split_once(one.as_str()) {
        Some((before, after)) => format!("{before}{text}{after}"),
        None => format!("-{text}"),
    }
}

fn failure(function: &str, message: &str) -> Mf2Error {
    Mf2Error::Function {
        function: function.into(),
        message: message.into(),
    }
}

fn plural_rules(locale: &Locale, function: &str) -> Result<PluralRules, Mf2Error> {
    PluralRules::try_new_cardinal(locale.into())
        .map_err(|error| failure(function, &error.to_string()))
}

/// The symbol of a currency in a locale, or nothing when the locale has none and the code is used.
fn symbol(
    locale: &Locale,
    currency: CurrencyType,
    width: icu_experimental::dimension::provider::currency::symbols::CurrencySymbolWidth,
) -> Result<Option<String>, Mf2Error> {
    let mut buffer = Default::default();
    let attributes = CurrencySymbolsV1::make_attributes(currency, width, &mut buffer);
    let symbol = load::<CurrencySymbolsV1>(locale, Some(attributes.as_str()))?;

    Ok(symbol.map(|symbol| symbol.get().as_str().to_owned()))
}

/// Loads the data of one kind for a locale, or nothing when there is none for it.
fn load<M>(locale: &Locale, attributes: Option<&str>) -> Result<Option<DataPayload<M>>, Mf2Error>
where
    M: DataMarker,
    Baked: DataProvider<M>,
{
    Ok(load_ranked(locale, attributes)?.map(|(payload, _)| payload))
}

/// Loads data as [`load`] does, and also says how far from the locale it was found.
///
/// The distance is 0 for the locale itself, 1 for a parent such as `fr` for `fr-CA`, and 2 for the data shared by all locales.
fn load_ranked<M>(
    locale: &Locale,
    attributes: Option<&str>,
) -> Result<Option<(DataPayload<M>, u8)>, Mf2Error>
where
    M: DataMarker,
    Baked: DataProvider<M>,
{
    let data_locale = M::make_locale(LocalePreferences::from(locale));
    let attributes = match attributes {
        Some(attributes) => match DataMarkerAttributes::try_from_str(attributes) {
            Ok(attributes) => attributes,
            Err(_) => return Ok(None),
        },
        None => Default::default(),
    };

    // A missing entry is an answer here and not a fault, so it is not to be logged.
    let mut metadata = DataRequestMetadata::default();
    metadata.silent = true;

    let response = DataProvider::<M>::load(
        &Baked,
        DataRequest {
            id: DataIdentifierBorrowed::for_marker_attributes_and_locale(attributes, &data_locale),
            metadata,
        },
    )
    .allow_identifier_not_found()
    .map_err(|error| failure("number", &error.to_string()))?;

    Ok(response.map(|response| {
        let distance = match response.metadata.locale {
            None => 0,
            Some(found) if found.is_unknown() => 2,
            Some(_) => 1,
        };

        (response.payload, distance)
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::error::Mf2Error;
    use crate::format::BidiIsolation;
    use crate::resolver::Mf2Resolver;
    use crate::value::Mf2Value;

    /// Formats `source` with `$n` set to `value`, and returns the text and the errors.
    fn show(locale: &str, source: &str, value: impl Into<Mf2Value>) -> (String, Vec<Mf2Error>) {
        let message = crate::parse(source).unwrap();
        let variables = HashMap::from([("n".to_owned(), value.into())]);
        let formatted = Mf2Resolver::new()
            .with_bidi_isolation(BidiIsolation::None)
            .format_in(&message, &variables, locale);

        (formatted.to_string(), formatted.errors)
    }

    fn text(locale: &str, source: &str, value: impl Into<Mf2Value>) -> String {
        let (text, errors) = show(locale, source, value);

        assert_eq!(errors, [], "{source}");

        text
    }

    #[test]
    fn percent() {
        assert_eq!(text("en", "{$n :percent}", 0.256), "26%");
        assert_eq!(
            text("en", "{$n :percent maximumFractionDigits=1}", 0.256),
            "25.6%"
        );
        assert_eq!(
            text("en", "{$n :percent minimumFractionDigits=1}", 0.5),
            "50.0%"
        );
        assert_eq!(text("en", "{$n :percent}", 12.5), "1,250%");
        assert_eq!(text("fr-CA", "{$n :percent}", 12.5), "1\u{a0}250\u{a0}%");
    }

    #[test]
    fn percent_sign() {
        assert_eq!(text("en", "{$n :percent}", -0.25), "-25%");
        assert_eq!(text("en", "{$n :percent signDisplay=always}", 0.25), "+25%");
        assert_eq!(text("en", "{$n :percent signDisplay=never}", -0.25), "25%");
    }

    #[test]
    fn percent_selection() {
        let source = ".input {$n :percent} .match $n 1 {{exact}} one {{one}} * {{other}}";

        assert_eq!(text("en", source, 0.01), "exact");
        assert_eq!(
            text(
                "fr",
                ".input {$n :percent} .match $n one {{one}} * {{other}}",
                0.01
            ),
            "one"
        );
        assert_eq!(text("en", source, 1), "other");
    }

    #[test]
    fn percent_keeps_operand_value() {
        // The value handed on is the fraction, so a second `:percent` shows the same percentage.
        assert_eq!(
            text("en", ".local $a = {$n :percent} {{{$a :percent}}}", 0.5),
            "50%"
        );
    }

    #[test]
    fn currency_symbol() {
        assert_eq!(
            text("en-US", "{$n :currency currency=USD}", 1234.5),
            "$1,234.50"
        );
        assert_eq!(
            text("en-US", "{$n :currency currency=usd}", 1234.5),
            "$1,234.50"
        );
        assert_eq!(text("en-US", "{$n :currency currency=CAD}", 5), "CA$5.00");
        assert_eq!(text("en-CA", "{$n :currency currency=CAD}", 5), "$5.00");
        assert_eq!(
            text("fr-CA", "{$n :currency currency=CAD}", 1234.5),
            "1\u{a0}234,50\u{a0}$"
        );
        assert_eq!(
            text("de", "{$n :currency currency=EUR}", 1234.5),
            "1.234,50\u{a0}€"
        );
    }

    #[test]
    fn currency_display() {
        let show = |display: &str, value: i32| {
            text(
                "en-US",
                &format!("{{$n :currency currency=CAD currencyDisplay={display}}}"),
                value,
            )
        };

        assert_eq!(show("symbol", 5), "CA$5.00");
        assert_eq!(show("narrowSymbol", 5), "$5.00");
        assert_eq!(show("code", 5), "CAD\u{a0}5.00");
        assert_eq!(show("name", 5), "5.00 Canadian dollars");
        assert_eq!(show("never", 5), "5.00");
    }

    #[test]
    fn currency_name_plural() {
        let source = "{$n :currency currency=USD currencyDisplay=name fractionDigits=0}";

        assert_eq!(text("en", source, 1), "1 US dollar");
        assert_eq!(text("en", source, 2), "2 US dollars");
        assert_eq!(text("fr", source, 2), "2 dollars des États-Unis");
    }

    #[test]
    fn currency_digits() {
        // The yen has no fraction, and a currency the data does not know is written with two digits and its code.
        assert_eq!(
            text("en-US", "{$n :currency currency=JPY}", 1234.5),
            "¥1,235"
        );
        assert_eq!(
            text("en-US", "{$n :currency currency=XYZ}", 5),
            "XYZ\u{a0}5.00"
        );
        assert_eq!(
            text(
                "en-US",
                "{$n :currency currency=USD fractionDigits=4}",
                1.23456
            ),
            "$1.2346"
        );
        assert_eq!(
            text("en-US", "{$n :currency currency=USD fractionDigits=0}", 1.5),
            "$2"
        );
        assert_eq!(
            text(
                "en-US",
                "{$n :currency currency=USD fractionDigits=auto}",
                1.5
            ),
            "$1.50"
        );
    }

    #[test]
    fn currency_strip_if_integer() {
        let source = "{$n :currency currency=USD trailingZeroDisplay=stripIfInteger}";

        assert_eq!(text("en-US", source, 5), "$5");
        assert_eq!(text("en-US", source, 5.01), "$5.01");
    }

    #[test]
    fn currency_negative() {
        assert_eq!(
            text("en-US", "{$n :currency currency=USD}", -1234.5),
            "-$1,234.50"
        );
        assert_eq!(
            text(
                "en-US",
                "{$n :currency currency=USD currencySign=accounting}",
                -1234.5
            ),
            "($1,234.50)"
        );
        assert_eq!(
            text("fr-CA", "{$n :currency currency=CAD}", -5),
            "-5,00\u{a0}$"
        );
        assert_eq!(
            text(
                "en-US",
                "{$n :currency currency=USD currencyDisplay=never}",
                -5
            ),
            "-5.00"
        );
    }

    #[test]
    fn currency_grouping() {
        assert_eq!(
            text(
                "en-US",
                "{$n :currency currency=USD useGrouping=never}",
                1234567
            ),
            "$1234567.00"
        );
    }

    #[test]
    fn currency_missing() {
        let (text, errors) = show("en", "{$n :currency}", 2);

        assert_eq!(text, "{$n}");
        assert!(matches!(errors[..], [Mf2Error::BadOperand { .. }]));

        let (text, errors) = show("en", "{$n :currency currency=DOLLAR}", 2);

        assert_eq!(text, "{$n}");
        assert!(matches!(errors[0], Mf2Error::BadOption { .. }));
    }

    #[test]
    fn currency_of_operand_stays() {
        let source = ".local $a = {$n :currency currency=EUR} {{{$a :currency currency=USD}}}";
        let (text, errors) = show("en", source, 2);

        assert_eq!(text, "€2.00");
        assert!(matches!(errors[..], [Mf2Error::BadOption { .. }]));
        assert_eq!(
            self::text(
                "en",
                ".local $a = {$n :currency currency=EUR} {{{$a :currency}}}",
                2
            ),
            "€2.00"
        );
    }

    #[test]
    fn currency_does_not_select() {
        let source = ".local $a = {$n :currency currency=EUR} .match $a * {{other}}";
        let (text, errors) = show("en", source, 2);

        assert_eq!(text, "other");
        assert!(matches!(errors[..], [Mf2Error::BadSelector(_)]));
    }

    #[test]
    fn unit_display() {
        assert_eq!(
            text("en", "{$n :unit unit=kilometer}", 1234.5),
            "1,234.5 km"
        );
        assert_eq!(
            text("en", "{$n :unit unit=kilometer unitDisplay=long}", 1),
            "1 kilometer"
        );
        assert_eq!(
            text("en", "{$n :unit unit=kilometer unitDisplay=long}", 2),
            "2 kilometers"
        );
        assert_eq!(
            text("en-CA", "{$n :unit unit=kilometer unitDisplay=long}", 2),
            "2 kilometres"
        );
        assert_eq!(
            text("en", "{$n :unit unit=foot unitDisplay=long}", 2),
            "2 feet"
        );
        assert_eq!(
            text("fr-CA", "{$n :unit unit=hour unitDisplay=long}", 2.5),
            "2,5\u{a0}heures"
        );
        assert_eq!(
            text("de", "{$n :unit unit=kilogram unitDisplay=long}", 2),
            "2 Kilogramm"
        );
    }

    #[test]
    fn unit_number_options() {
        assert_eq!(
            text(
                "en",
                "{$n :unit unit=second signDisplay=always maximumFractionDigits=1}",
                2.56
            ),
            "+2.6 sec"
        );
        assert_eq!(
            text(
                "en",
                ".local $a = {$n :unit unit=liter minimumFractionDigits=2} {{{$a :unit}}}",
                2
            ),
            "2.00 L"
        );
    }

    #[test]
    fn unit_without_name() {
        let (text, errors) = show("en", "{$n :unit unit=kilometer-per-hour}", 2);

        assert_eq!(text, "{$n}");
        assert!(matches!(
            errors[..],
            [Mf2Error::UnsupportedOperation { .. }]
        ));
    }

    #[test]
    fn unit_missing() {
        let (text, errors) = show("en", "{$n :unit}", 2);

        assert_eq!(text, "{$n}");
        assert!(matches!(errors[..], [Mf2Error::BadOperand { .. }]));
    }

    #[test]
    fn unit_usage() {
        // Conversion is not provided, so the measure stays in its own unit and the request is reported.
        let (text, errors) = show("en", "{$n :unit unit=meter usage=road}", 2);

        assert_eq!(text, "2 m");
        assert!(matches!(
            errors[..],
            [Mf2Error::UnsupportedOperation { .. }]
        ));
    }
}
