//! The number functions of the specification: `:number`, `:integer` and `:offset`.
//!
//! Digits, grouping and decimal marks come from `icu_decimal`, and plural categories from `icu_plurals`.
//! `:percent`, `:currency` and `:unit` in [`super::dimension`] are numbers too, and share the options and rounding here.

use fixed_decimal::{
    Decimal, RoundingIncrement, SignDisplay, SignedRoundingMode, UnsignedRoundingMode,
};
use icu_decimal::DecimalFormatter;
use icu_decimal::options::{DecimalFormatterOptions, GroupingStrategy};
use icu_locale_core::Locale;
use icu_plurals::{PluralCategory, PluralRules};

use crate::error::Mf2Error;
use crate::format::Direction;
#[cfg(feature = "dimension")]
use crate::functions::dimension;
use crate::functions::{Mf2Context, Mf2Function, OptionValue, Options, ResolvedValue, Selector};
use crate::locale;
use crate::value::Mf2Value;

/// The `:number` function.
///
/// It shows a number the way the locale writes it, and in `.match` it chooses a variant by exact value or by plural category.
pub struct NumberFunction;

/// The `:integer` function.
///
/// It is `:number` for whole numbers: a fraction is dropped, not rounded.
pub struct IntegerFunction;

/// The `:offset` function.
///
/// It adds to or subtracts from a number, as in `{$count :offset subtract=1}`.
pub struct OffsetFunction;

impl Mf2Function for NumberFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        Ok(Box::new(ResolvedNumber::resolve(
            Kind::Number,
            operand,
            options,
            context,
        )?))
    }
}

impl Mf2Function for IntegerFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        Ok(Box::new(ResolvedNumber::resolve(
            Kind::Integer,
            operand,
            options,
            context,
        )?))
    }
}

impl Mf2Function for OffsetFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        // The operand is checked first, so that a bad operand is reported as such whatever the options are.
        let mut number = ResolvedNumber::resolve(Kind::Offset, operand, Options::empty(), context)?;
        let bad_option = |option: &str, message: &str| Mf2Error::BadOption {
            function: Kind::Offset.name().into(),
            option: option.into(),
            message: message.into(),
        };

        let amount = match (options.get("add"), options.get("subtract")) {
            (Some(add), None) => i128::from(
                digit_size(&add.value)
                    .ok_or_else(|| bad_option("add", "expected a whole number from 0 to 99"))?,
            ),
            (None, Some(subtract)) => {
                -i128::from(digit_size(&subtract.value).ok_or_else(|| {
                    bad_option("subtract", "expected a whole number from 0 to 99")
                })?)
            }
            (Some(_), Some(_)) => {
                return Err(bad_option("subtract", "`add` is already given"));
            }
            (None, None) => {
                return Err(bad_option("add", "one of `add` and `subtract` is required"));
            }
        };

        number.decimal =
            add_integer(&number.decimal, amount).ok_or_else(|| Mf2Error::UnsupportedOperation {
                function: Kind::Offset.name().into(),
                message: "the number is too large to add to".into(),
            })?;

        Ok(Box::new(number))
    }
}

/// Which of the number functions made a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Number,
    Integer,
    Offset,
    #[cfg(feature = "dimension")]
    Percent,
    #[cfg(feature = "dimension")]
    Currency,
    #[cfg(feature = "dimension")]
    Unit,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Integer => "integer",
            Self::Offset => "offset",
            #[cfg(feature = "dimension")]
            Self::Percent => "percent",
            #[cfg(feature = "dimension")]
            Self::Currency => "currency",
            #[cfg(feature = "dimension")]
            Self::Unit => "unit",
        }
    }

    /// The option names the function understands on its own expression.
    fn own_options(self) -> &'static [&'static str] {
        match self {
            Self::Number | Self::Offset => &NUMBER_OPTIONS,
            Self::Integer => &INTEGER_OPTIONS,
            #[cfg(feature = "dimension")]
            Self::Percent => &dimension::PERCENT_OPTIONS,
            #[cfg(feature = "dimension")]
            Self::Currency => &dimension::CURRENCY_OPTIONS,
            #[cfg(feature = "dimension")]
            Self::Unit => &dimension::UNIT_OPTIONS,
        }
    }

    /// Whether the function takes the option `name` over from its operand.
    fn inherits(self, name: &str) -> bool {
        match self {
            Self::Number | Self::Offset => NUMBER_OPTIONS.contains(&name),
            Self::Integer => {
                NUMBER_OPTIONS.contains(&name) && !NOT_INHERITED_BY_INTEGER.contains(&name)
            }
            #[cfg(feature = "dimension")]
            Self::Percent | Self::Currency | Self::Unit => self.own_options().contains(&name),
        }
    }
}

/// The option names `:number` understands.
const NUMBER_OPTIONS: [&str; 12] = [
    "select",
    "signDisplay",
    "useGrouping",
    "minimumIntegerDigits",
    "minimumFractionDigits",
    "maximumFractionDigits",
    "minimumSignificantDigits",
    "maximumSignificantDigits",
    "trailingZeroDisplay",
    "roundingPriority",
    "roundingIncrement",
    "roundingMode",
];

/// The option names `:integer` understands.
const INTEGER_OPTIONS: [&str; 5] = [
    "select",
    "signDisplay",
    "useGrouping",
    "minimumIntegerDigits",
    "maximumSignificantDigits",
];

/// The options `:integer` does not take over from its operand.
const NOT_INHERITED_BY_INTEGER: [&str; 3] = [
    "minimumFractionDigits",
    "maximumFractionDigits",
    "minimumSignificantDigits",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Select {
    Plural,
    Ordinal,
    Exact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoundingPriority {
    Auto,
    MorePrecision,
    LessPrecision,
}

/// The options of a number, read into the types that formatting uses.
#[derive(Debug, Clone)]
struct Settings {
    /// How the number chooses a variant, or nothing when it cannot.
    select: Option<Select>,
    sign_display: SignDisplay,
    grouping: GroupingStrategy,
    minimum_integer_digits: Option<i16>,
    minimum_fraction_digits: Option<i16>,
    maximum_fraction_digits: Option<i16>,
    minimum_significant_digits: Option<i16>,
    maximum_significant_digits: Option<i16>,
    strip_if_integer: bool,
    rounding_priority: RoundingPriority,
    rounding_increment: u16,
    rounding_mode: SignedRoundingMode,
    /// What `:currency` and `:unit` add.
    #[cfg(feature = "dimension")]
    dimension: dimension::Settings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            select: Some(Select::Plural),
            sign_display: SignDisplay::Auto,
            grouping: GroupingStrategy::Auto,
            minimum_integer_digits: None,
            minimum_fraction_digits: None,
            maximum_fraction_digits: None,
            minimum_significant_digits: None,
            maximum_significant_digits: None,
            strip_if_integer: false,
            rounding_priority: RoundingPriority::Auto,
            rounding_increment: 1,
            rounding_mode: SignedRoundingMode::Unsigned(UnsignedRoundingMode::HalfExpand),
            #[cfg(feature = "dimension")]
            dimension: dimension::Settings::default(),
        }
    }
}

impl Settings {
    /// Reads `options`, and removes and reports each one whose value cannot be used.
    fn read(kind: Kind, options: &mut Options, context: &mut Mf2Context<'_>) -> Self {
        let mut settings = Self::default();
        let mut bad = Vec::new();

        for (name, option) in options.iter() {
            let text = option.value.as_display();
            let digits = digit_size(&option.value);

            let understood = match name {
                "select" => {
                    // A variable could change the keys a translator has to write, so only a literal is accepted.
                    let select = match text.as_str() {
                        "plural" => Some(Select::Plural),
                        "ordinal" => Some(Select::Ordinal),
                        "exact" => Some(Select::Exact),
                        _ => None,
                    };

                    settings.select = select.filter(|_| option.literal);

                    settings.select.is_some()
                }
                "signDisplay" => read_into(
                    &mut settings.sign_display,
                    match text.as_str() {
                        "auto" => Some(SignDisplay::Auto),
                        "always" => Some(SignDisplay::Always),
                        "exceptZero" => Some(SignDisplay::ExceptZero),
                        "negative" => Some(SignDisplay::Negative),
                        "never" => Some(SignDisplay::Never),
                        _ => None,
                    },
                ),
                "useGrouping" => read_into(
                    &mut settings.grouping,
                    match text.as_str() {
                        "auto" => Some(GroupingStrategy::Auto),
                        "always" => Some(GroupingStrategy::Always),
                        "never" => Some(GroupingStrategy::Never),
                        "min2" => Some(GroupingStrategy::Min2),
                        _ => None,
                    },
                ),
                "minimumIntegerDigits" => {
                    read_into(&mut settings.minimum_integer_digits, digits.map(Some))
                }
                "minimumFractionDigits" => {
                    read_into(&mut settings.minimum_fraction_digits, digits.map(Some))
                }
                "maximumFractionDigits" => {
                    read_into(&mut settings.maximum_fraction_digits, digits.map(Some))
                }
                "minimumSignificantDigits" => read_into(
                    &mut settings.minimum_significant_digits,
                    digits.filter(|digits| *digits > 0).map(Some),
                ),
                "maximumSignificantDigits" => read_into(
                    &mut settings.maximum_significant_digits,
                    digits.filter(|digits| *digits > 0).map(Some),
                ),
                "trailingZeroDisplay" => read_into(
                    &mut settings.strip_if_integer,
                    match text.as_str() {
                        "auto" => Some(false),
                        "stripIfInteger" => Some(true),
                        _ => None,
                    },
                ),
                "roundingPriority" => read_into(
                    &mut settings.rounding_priority,
                    match text.as_str() {
                        "auto" => Some(RoundingPriority::Auto),
                        "morePrecision" => Some(RoundingPriority::MorePrecision),
                        "lessPrecision" => Some(RoundingPriority::LessPrecision),
                        _ => None,
                    },
                ),
                "roundingIncrement" => read_into(
                    &mut settings.rounding_increment,
                    text.parse::<u16>()
                        .ok()
                        .filter(|increment| increment_of(*increment).is_some()),
                ),
                "roundingMode" => read_into(
                    &mut settings.rounding_mode,
                    match text.as_str() {
                        "ceil" => Some(SignedRoundingMode::Ceil),
                        "floor" => Some(SignedRoundingMode::Floor),
                        "expand" => Some(UnsignedRoundingMode::Expand.into_signed()),
                        "trunc" => Some(UnsignedRoundingMode::Trunc.into_signed()),
                        "halfCeil" => Some(SignedRoundingMode::HalfCeil),
                        "halfFloor" => Some(SignedRoundingMode::HalfFloor),
                        "halfExpand" => Some(UnsignedRoundingMode::HalfExpand.into_signed()),
                        "halfTrunc" => Some(UnsignedRoundingMode::HalfTrunc.into_signed()),
                        "halfEven" => Some(UnsignedRoundingMode::HalfEven.into_signed()),
                        _ => None,
                    },
                ),
                #[cfg(feature = "dimension")]
                "fractionDigits" => match text.as_str() {
                    "auto" => read_into(&mut settings.dimension.fraction_digits, Some(None)),
                    _ => read_into(&mut settings.dimension.fraction_digits, digits.map(Some)),
                },
                #[cfg(feature = "dimension")]
                _ => settings.dimension.read(name, &text),
                #[cfg(not(feature = "dimension"))]
                _ => true,
            };

            if !understood {
                bad.push((name.to_owned(), text));
            }
        }

        for (name, text) in bad {
            // A `select` that cannot be used stays with the value, so that a later function also refuses to select on it.
            if name != "select" {
                options.remove(&name);
            }

            context.report(Mf2Error::BadOption {
                function: kind.name().into(),
                option: name,
                message: format!("`{text}` cannot be used here"),
            });
        }

        match kind {
            Kind::Integer => {
                settings.minimum_fraction_digits = None;
                settings.maximum_fraction_digits = Some(0);
                settings.minimum_significant_digits = None;
            }
            // The specification gives a percentage plural selection only.
            #[cfg(feature = "dimension")]
            Kind::Percent => settings.select = Some(Select::Plural),
            // An amount of money or a measure does not choose a variant.
            #[cfg(feature = "dimension")]
            Kind::Currency | Kind::Unit => settings.select = None,
            Kind::Number | Kind::Offset => {}
        }

        settings
    }
}

/// Stores `value` in `target` when there is one, and returns whether there was.
fn read_into<T>(target: &mut T, value: Option<T>) -> bool {
    match value {
        Some(value) => {
            *target = value;

            true
        }
        None => false,
    }
}

trait IntoSigned {
    fn into_signed(self) -> SignedRoundingMode;
}

impl IntoSigned for UnsignedRoundingMode {
    fn into_signed(self) -> SignedRoundingMode {
        SignedRoundingMode::Unsigned(self)
    }
}

/// How a rounding increment is applied: how far the rounding position moves left, and the multiple rounded to there.
fn increment_of(increment: u16) -> Option<(i16, RoundingIncrement)> {
    Some(match increment {
        1 => (0, RoundingIncrement::MultiplesOf1),
        2 => (0, RoundingIncrement::MultiplesOf2),
        5 => (0, RoundingIncrement::MultiplesOf5),
        10 => (1, RoundingIncrement::MultiplesOf1),
        20 => (1, RoundingIncrement::MultiplesOf2),
        25 => (0, RoundingIncrement::MultiplesOf25),
        50 => (1, RoundingIncrement::MultiplesOf5),
        100 => (2, RoundingIncrement::MultiplesOf1),
        200 => (2, RoundingIncrement::MultiplesOf2),
        250 => (1, RoundingIncrement::MultiplesOf25),
        500 => (2, RoundingIncrement::MultiplesOf5),
        1000 => (3, RoundingIncrement::MultiplesOf1),
        2000 => (3, RoundingIncrement::MultiplesOf2),
        2500 => (2, RoundingIncrement::MultiplesOf25),
        5000 => (3, RoundingIncrement::MultiplesOf5),
        _ => return None,
    })
}

/// Whether `text` is a number as the specification writes one (`number-literal`).
///
/// `1`, `-1.5` and `1.5e3` are numbers; `01`, `+1`, `1.` and `.5` are not.
pub fn is_number_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = usize::from(bytes.first() == Some(&b'-'));
    let digits = |from: usize| {
        bytes[from..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };

    let whole = digits(index);

    if whole == 0 || (whole > 1 && bytes[index] == b'0') {
        return false;
    }

    index += whole;

    if bytes.get(index) == Some(&b'.') {
        let fraction = digits(index + 1);

        if fraction == 0 {
            return false;
        }

        index += 1 + fraction;
    }

    if matches!(bytes.get(index), Some(b'e' | b'E')) {
        index += 1;

        if matches!(bytes.get(index), Some(b'-' | b'+')) {
            index += 1;
        }

        let exponent = digits(index);

        if exponent == 0 {
            return false;
        }

        index += exponent;
    }

    index == bytes.len()
}

/// Reads an option that counts digits: a whole number from 0 to 99.
fn digit_size(value: &Mf2Value) -> Option<i16> {
    let digits = match value {
        Mf2Value::Integer(n) => i16::try_from(*n).ok()?,
        Mf2Value::Number(n) if n.fract() == 0.0 && (0.0..=99.0).contains(n) => *n as i16,
        Mf2Value::Number(_) => return None,
        Mf2Value::String(text) => {
            let is_canonical = text == "0" || !text.starts_with('0');

            if !is_canonical || !text.bytes().all(|byte| byte.is_ascii_digit()) {
                return None;
            }

            text.parse().ok()?
        }
    };

    (0..=99).contains(&digits).then_some(digits)
}

/// The number a value stands for, when it is one.
fn decimal_of(value: &Mf2Value) -> Option<Decimal> {
    match value {
        Mf2Value::Integer(n) => Some(Decimal::from(*n)),
        // Rust writes a float with the fewest digits that read back as the same float, and never with an exponent.
        Mf2Value::Number(n) if n.is_finite() => Decimal::try_from_str(&n.to_string()).ok(),
        Mf2Value::Number(_) => None,
        Mf2Value::String(text) if is_number_literal(text) => {
            // `fixed_decimal` reads `1e3` and `1e-3`, and not the `1e+3` the specification also allows.
            // It also keeps the zero of `0.42e1` in front of the shifted digits, as `04.2`.
            let mut decimal = Decimal::try_from_str(&text.replace('+', "")).ok()?;
            decimal.trim_start();

            Some(decimal)
        }
        Mf2Value::String(_) => None,
    }
}

/// Adds a whole number to a decimal, or returns nothing when the result is out of reach.
fn add_integer(decimal: &Decimal, amount: i128) -> Option<Decimal> {
    let text = decimal.to_string();
    let is_negative = text.starts_with('-');
    let unsigned = text.trim_start_matches(['-', '+']);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));

    let scale = 10_i128.checked_pow(u32::try_from(fraction.len()).ok()?)?;
    let mut scaled: i128 = format!("{whole}{fraction}").parse().ok()?;

    if is_negative {
        scaled = -scaled;
    }

    let sum = scaled.checked_add(amount.checked_mul(scale)?)?;
    let digits = format!(
        "{:0>width$}",
        sum.unsigned_abs(),
        width = fraction.len() + 1
    );
    let (whole, fraction) = digits.split_at(digits.len() - fraction.len());
    let sign = if sum < 0 { "-" } else { "" };

    if fraction.is_empty() {
        return Decimal::try_from_str(&format!("{sign}{whole}")).ok();
    }

    Decimal::try_from_str(&format!("{sign}{whole}.{fraction}")).ok()
}

/// A number resolved by `:number`, `:integer` or `:offset`, or given to a message with no function.
#[derive(Debug, Clone)]
pub struct ResolvedNumber {
    kind: Kind,
    /// The number before any rounding for display.
    decimal: Decimal,
    settings: Settings,
    /// The options a later function inherits.
    options: Options,
    locale: Locale,
}

impl ResolvedNumber {
    /// A number given to a message with no function: shown as `:number` shows it, and not able to choose a variant.
    pub(crate) fn plain(value: &Mf2Value, locale: &str) -> Option<Self> {
        if matches!(value, Mf2Value::String(_)) {
            return None;
        }

        Some(Self {
            kind: Kind::Number,
            decimal: decimal_of(value)?,
            settings: Settings {
                select: None,
                ..Settings::default()
            },
            options: Options::new(),
            locale: locale::parse(locale),
        })
    }

    pub(super) fn resolve(
        kind: Kind,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Self, Mf2Error> {
        let bad_operand = |message: String| Mf2Error::BadOperand {
            function: kind.name().into(),
            message,
        };

        let Some(operand) = operand else {
            return Err(bad_operand("there is no number to show".into()));
        };

        let value = operand.value();
        let mut decimal = decimal_of(&value)
            .ok_or_else(|| bad_operand(format!("`{}` is not a number", value.as_display())))?;

        if kind == Kind::Integer {
            decimal.trunc(0);
        }

        // The operand's options come first and the expression's own replace them.
        let mut merged = Options::new();

        for (name, option) in operand.options().iter() {
            if kind.inherits(name) {
                merged.set(
                    name,
                    OptionValue {
                        value: option.value.clone(),
                        literal: false,
                    },
                );
            }
        }

        for (name, option) in options.iter() {
            if !kind.own_options().contains(&name) {
                continue;
            }

            // The currency or unit that came with the operand is part of its value, and an option cannot replace it.
            #[cfg(feature = "dimension")]
            if dimension::is_identity(kind, name) && merged.get(name).is_some() {
                context.report(Mf2Error::BadOption {
                    function: kind.name().into(),
                    option: name.into(),
                    message: format!("the operand already has a {name}"),
                });

                continue;
            }

            merged.set(name, option.clone());
        }

        #[cfg(feature = "dimension")]
        if kind == Kind::Unit && merged.remove("usage").is_some() {
            context.report(Mf2Error::UnsupportedOperation {
                function: kind.name().into(),
                message: "converting to the units of a usage is not provided".into(),
            });
        }

        let settings = Settings::read(kind, &mut merged, context);

        #[cfg(feature = "dimension")]
        if let Some(missing) = settings.dimension.missing(kind) {
            return Err(bad_operand(format!("there is no {missing} to show it in")));
        }

        // What is handed on was not written as a literal on the expression that receives it.
        let mut inherited = Options::new();

        for (name, option) in merged.iter() {
            inherited.set(
                name,
                OptionValue {
                    value: option.value.clone(),
                    literal: false,
                },
            );
        }

        Ok(Self {
            kind,
            decimal,
            settings,
            options: inherited,
            locale: locale::parse(context.locale),
        })
    }

    /// The number rounded and padded as its options ask, without its sign display.
    fn rounded(&self) -> Decimal {
        let settings = &self.settings;
        let mut decimal = self.decimal.clone();
        let top = |decimal: &Decimal| match decimal.is_zero() {
            true => 0,
            false => decimal.nonzero_magnitude_start(),
        };

        // The fraction digits used when the options name none.
        let (default_minimum, default_maximum) = match self.kind {
            #[cfg(feature = "dimension")]
            Kind::Percent => {
                decimal.multiply_pow10(2);
                decimal.trim_start();

                (0, 0)
            }
            #[cfg(feature = "dimension")]
            Kind::Currency => {
                let digits = settings.dimension.currency_digits();

                (digits, digits)
            }
            _ => (0, 3),
        };

        let minimum_fraction = settings.minimum_fraction_digits.unwrap_or(default_minimum);
        let maximum_fraction = settings
            .maximum_fraction_digits
            .unwrap_or(default_maximum)
            .max(minimum_fraction);
        let minimum_significant = settings.minimum_significant_digits.unwrap_or(1);
        let maximum_significant = settings
            .maximum_significant_digits
            .unwrap_or(21)
            .max(minimum_significant);

        let has_significant = settings.minimum_significant_digits.is_some()
            || settings.maximum_significant_digits.is_some();
        let fraction_position = -maximum_fraction;
        let significant_position = top(&decimal) - maximum_significant + 1;

        let by_significant = match settings.rounding_priority {
            _ if !has_significant => false,
            RoundingPriority::Auto => true,
            RoundingPriority::MorePrecision => significant_position < fraction_position,
            RoundingPriority::LessPrecision => significant_position > fraction_position,
        };

        let (shift, increment) = increment_of(settings.rounding_increment)
            .unwrap_or((0, RoundingIncrement::MultiplesOf1));

        if by_significant {
            decimal.round_with_mode_and_increment(
                significant_position + shift,
                settings.rounding_mode,
                increment,
            );
            decimal.trim_end();

            let position = top(&decimal) - minimum_significant + 1;
            decimal.pad_end(position);
        } else {
            decimal.round_with_mode_and_increment(
                fraction_position + shift,
                settings.rounding_mode,
                increment,
            );
            decimal.trim_end();
            decimal.pad_end(-minimum_fraction);
        }

        if let Some(digits) = settings.minimum_integer_digits {
            decimal.pad_start(digits);
        }

        if settings.strip_if_integer {
            decimal.trim_end_if_integer();
        }

        decimal
    }

    /// The text a variant key is compared with for an exact match.
    fn exact(&self) -> String {
        let decimal = self.rounded();

        if decimal.is_zero() && *decimal.magnitude_range().start() >= 0 {
            return "0".into();
        }

        decimal.to_string()
    }

    /// The plural category of the number, as a variant key.
    fn category(&self, select: Select) -> &'static str {
        let preferences = (&self.locale).into();
        let rules = match select {
            Select::Ordinal => PluralRules::try_new_ordinal(preferences),
            Select::Plural | Select::Exact => PluralRules::try_new_cardinal(preferences),
        };

        let Ok(rules) = rules else {
            return "other";
        };

        match rules.category_for(&self.rounded()) {
            PluralCategory::Zero => "zero",
            PluralCategory::One => "one",
            PluralCategory::Two => "two",
            PluralCategory::Few => "few",
            PluralCategory::Many => "many",
            PluralCategory::Other => "other",
        }
    }
}

impl ResolvedValue for ResolvedNumber {
    fn value(&self) -> Mf2Value {
        let text = self.decimal.to_string();

        if let Ok(integer) = text.parse::<i128>() {
            return Mf2Value::Integer(integer);
        }

        match text.parse::<f64>() {
            Ok(number) => Mf2Value::Number(number),
            Err(_) => Mf2Value::String(text),
        }
    }

    fn options(&self) -> &Options {
        &self.options
    }

    fn format(&self) -> Result<String, Mf2Error> {
        let mut decimal = self.rounded();
        decimal.apply_sign_display(self.settings.sign_display);

        let formatter = DecimalFormatter::try_new(
            (&self.locale).into(),
            DecimalFormatterOptions::from(self.settings.grouping),
        )
        .map_err(|error| Mf2Error::Function {
            function: self.kind.name().into(),
            message: error.to_string(),
        })?;

        match self.kind {
            #[cfg(feature = "dimension")]
            Kind::Percent => dimension::format_percent(&self.locale, formatter, &decimal),
            #[cfg(feature = "dimension")]
            Kind::Currency => {
                self.settings
                    .dimension
                    .format_currency(&self.locale, &formatter, &decimal)
            }
            #[cfg(feature = "dimension")]
            Kind::Unit => self
                .settings
                .dimension
                .format_unit(&self.locale, &formatter, &decimal),
            _ => Ok(formatter.format(&decimal).to_string()),
        }
    }

    fn direction(&self) -> Direction {
        locale::direction(&self.locale)
    }

    fn selector(&self) -> Option<&dyn Selector> {
        if self.settings.select.is_some() {
            return Some(self);
        }

        None
    }
}

impl Selector for ResolvedNumber {
    fn matches(&self, key: &str) -> Result<bool, Mf2Error> {
        if is_number_literal(key) {
            return Ok(key == self.exact());
        }

        if !matches!(key, "zero" | "one" | "two" | "few" | "many" | "other") {
            return Err(Mf2Error::BadVariantKey {
                function: "number".into(),
                key: key.into(),
            });
        }

        match self.settings.select {
            Some(select @ (Select::Plural | Select::Ordinal)) => Ok(key == self.category(select)),
            Some(Select::Exact) | None => Ok(false),
        }
    }

    fn better_than(&self, key: &str, other: &str) -> bool {
        is_number_literal(key) && !is_number_literal(other)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::functions::ResolvedText;

    fn option(value: &str) -> OptionValue {
        OptionValue {
            value: value.into(),
            literal: true,
        }
    }

    fn resolve(
        function: &dyn Mf2Function,
        locale: &str,
        value: Mf2Value,
        options: &[(&str, &str)],
    ) -> (Result<Box<dyn ResolvedValue>, Mf2Error>, Vec<Mf2Error>) {
        let mut errors = Vec::new();
        let mut set = Options::new();

        for (name, value) in options {
            set.set(name, option(value));
        }

        let operand: Box<dyn ResolvedValue> = match ResolvedNumber::plain(&value, locale) {
            Some(number) => Box::new(number),
            None => Box::new(ResolvedText::new(value.as_display())),
        };

        let result = function.call(
            Some(operand.as_ref()),
            &set,
            &mut Mf2Context::new(locale, &mut errors),
        );

        (result, errors)
    }

    fn number(locale: &str, value: impl Into<Mf2Value>, options: &[(&str, &str)]) -> String {
        let (result, errors) = resolve(&NumberFunction, locale, value.into(), options);

        assert_eq!(errors, []);

        result.unwrap().format().unwrap()
    }

    fn category(locale: &str, value: impl Into<Mf2Value>, options: &[(&str, &str)]) -> String {
        let (result, _) = resolve(&NumberFunction, locale, value.into(), options);
        let number = result.unwrap();
        let selector = number.selector().unwrap();

        ["zero", "one", "two", "few", "many", "other"]
            .into_iter()
            .find(|key| selector.matches(key).unwrap())
            .unwrap()
            .to_owned()
    }

    #[test]
    fn number_literal() {
        for text in [
            "0", "1", "-1", "10", "1.5", "-0.25", "1e3", "1.5E-3", "0.42e+1",
        ] {
            assert!(is_number_literal(text), "{text}");
        }

        for text in [
            "", "-", "01", "+1", "1.", ".5", "1e", "1e+", "1.e3", "0x1", "1 ",
        ] {
            assert!(!is_number_literal(text), "{text}");
        }
    }

    #[test]
    fn grouping_by_locale() {
        assert_eq!(number("en", 1_234_567, &[]), "1,234,567");
        assert_eq!(number("fr", 1_234_567, &[]), "1\u{202F}234\u{202F}567");
        assert_eq!(number("fr-CA", 1234.5, &[]), "1\u{A0}234,5");
        assert_eq!(number("de", 1234.5, &[]), "1.234,5");
        assert_eq!(
            number("en", 1_234_567, &[("useGrouping", "never")]),
            "1234567"
        );
    }

    #[test]
    fn large_numbers() {
        assert_eq!(
            number("en", u64::MAX, &[("useGrouping", "never")]),
            "18446744073709551615"
        );
        assert_eq!(
            number("en", 1e21, &[("useGrouping", "never")]),
            "1000000000000000000000"
        );
    }

    #[test]
    fn fraction_digits() {
        assert_eq!(number("en", 1.23456, &[]), "1.235");
        assert_eq!(number("en", 4.2, &[("minimumFractionDigits", "2")]), "4.20");
        assert_eq!(number("en", 2.5, &[("maximumFractionDigits", "0")]), "3");
        assert_eq!(
            number(
                "en",
                2.5,
                &[("maximumFractionDigits", "0"), ("roundingMode", "halfEven")]
            ),
            "2"
        );
        assert_eq!(number("en", "-4.20", &[]), "-4.2");
    }

    #[test]
    fn significant_digits() {
        assert_eq!(
            number("en", 123_456, &[("maximumSignificantDigits", "2")]),
            "120,000"
        );
        assert_eq!(
            number("en", 1.5, &[("minimumSignificantDigits", "4")]),
            "1.500"
        );
    }

    #[test]
    fn sign_display_and_integer_digits() {
        assert_eq!(number("en", 5, &[("signDisplay", "always")]), "+5");
        assert_eq!(number("en", -5, &[("signDisplay", "never")]), "5");
        assert_eq!(number("en", 5, &[("minimumIntegerDigits", "3")]), "005");
    }

    #[test]
    fn bad_option() {
        let (result, errors) = resolve(
            &NumberFunction,
            "en",
            4.2.into(),
            &[("minimumFractionDigits", "many")],
        );

        assert_eq!(result.unwrap().format().unwrap(), "4.2");
        assert!(matches!(errors[..], [Mf2Error::BadOption { .. }]));
    }

    #[test]
    fn bad_operand() {
        let (result, _) = resolve(&NumberFunction, "en", "abc".into(), &[]);

        assert!(matches!(result, Err(Mf2Error::BadOperand { .. })));

        let (result, _) = resolve(&NumberFunction, "en", f64::NAN.into(), &[]);

        assert!(matches!(result, Err(Mf2Error::BadOperand { .. })));
    }

    #[test]
    fn plural_category_by_locale() {
        assert_eq!(category("en", 1, &[]), "one");
        assert_eq!(category("en", 0, &[]), "other");
        assert_eq!(category("en", 1.5, &[]), "other");
        assert_eq!(category("zh", 1, &[]), "other");
        assert_eq!(category("fr", 0, &[]), "one");
        assert_eq!(category("fr", 1_000_000, &[]), "many");
        assert_eq!(category("fr-CA", 1.5, &[]), "one");
        assert_eq!(category("ru", 3, &[]), "few");
        assert_eq!(category("ru", 5, &[]), "many");
        assert_eq!(category("ar", 0, &[]), "zero");
        assert_eq!(category("ar", 2, &[]), "two");
    }

    #[test]
    fn plural_category_with_fraction_digits() {
        assert_eq!(
            category("en", 1, &[("minimumFractionDigits", "1")]),
            "other"
        );
    }

    #[test]
    fn ordinal_category() {
        assert_eq!(category("en", 2, &[("select", "ordinal")]), "two");
        assert_eq!(category("en", 3, &[("select", "ordinal")]), "few");
    }

    #[test]
    fn exact_key() {
        let (result, _) = resolve(&NumberFunction, "en", 1.into(), &[]);
        let number = result.unwrap();
        let selector = number.selector().unwrap();

        assert_eq!(selector.matches("1"), Ok(true));
        assert_eq!(selector.matches("2"), Ok(false));
        assert!(selector.better_than("1", "one"));
        assert!(!selector.better_than("one", "1"));
        assert!(matches!(
            selector.matches("lots"),
            Err(Mf2Error::BadVariantKey { .. })
        ));
    }

    #[test]
    fn select_exact() {
        let (result, _) = resolve(&NumberFunction, "en", 1.into(), &[("select", "exact")]);
        let number = result.unwrap();
        let selector = number.selector().unwrap();

        assert_eq!(selector.matches("1"), Ok(true));
        assert_eq!(selector.matches("one"), Ok(false));
    }

    #[test]
    fn integer_truncates() {
        let (result, _) = resolve(&IntegerFunction, "en", 4.7.into(), &[]);
        let integer = result.unwrap();

        assert_eq!(integer.format().unwrap(), "4");
        assert_eq!(integer.value(), Mf2Value::Integer(4));

        let (result, _) = resolve(&IntegerFunction, "en", (-4.7).into(), &[]);

        assert_eq!(result.unwrap().format().unwrap(), "-4");
    }

    #[test]
    fn offset() {
        let (result, _) = resolve(&OffsetFunction, "en", 41.into(), &[("add", "1")]);

        assert_eq!(result.unwrap().format().unwrap(), "42");

        let (result, _) = resolve(&OffsetFunction, "en", 0.5.into(), &[("subtract", "2")]);

        assert_eq!(result.unwrap().format().unwrap(), "-1.5");

        let (result, _) = resolve(&OffsetFunction, "en", 1.into(), &[]);

        assert!(matches!(result, Err(Mf2Error::BadOption { .. })));

        let (result, _) = resolve(
            &OffsetFunction,
            "en",
            1.into(),
            &[("add", "1"), ("subtract", "1")],
        );

        assert!(matches!(result, Err(Mf2Error::BadOption { .. })));
    }

    #[test]
    fn inherited_options() {
        let mut errors = Vec::new();
        let mut options = Options::new();
        options.set("signDisplay", option("always"));

        let first = NumberFunction
            .call(
                Some(&ResolvedNumber::plain(&41.into(), "en").unwrap()),
                &options,
                &mut Mf2Context::new("en", &mut errors),
            )
            .unwrap();

        let mut options = Options::new();
        options.set("add", option("1"));

        let second = OffsetFunction
            .call(
                Some(first.as_ref()),
                &options,
                &mut Mf2Context::new("en", &mut errors),
            )
            .unwrap();

        assert_eq!(second.format().unwrap(), "+42");
        assert_eq!(errors, []);
    }
}
