//! The date and time functions: `:date`, `:time` and `:datetime`.
//!
//! They are drafts in the specification, so their options can still change.
//! This module is behind the `datetime` feature, which is off by default for that reason.
//! The text comes from `icu_datetime`, and a move from one time zone to another is worked out by `jiff`.

use icu_calendar::Date;
use icu_datetime::DateTimeFormatter;
use icu_datetime::DateTimeFormatterPreferences;
use icu_datetime::fieldsets::builder::{DateFields, FieldSetBuilder, ZoneStyle};
use icu_datetime::options::{Length, TimePrecision};
use icu_locale_core::Locale;
use icu_locale_core::extensions::unicode::Value;
use icu_locale_core::preferences::extensions::unicode::keywords::{CalendarAlgorithm, HourCycle};
use icu_time::zone::{IanaParser, UtcOffset};
use icu_time::{DateTime, Time, ZonedDateTime};
use jiff::civil;
use jiff::tz::{Offset, TimeZone};

use crate::error::Mf2Error;
use crate::format::Direction;
use crate::functions::{Mf2Context, Mf2Function, OptionValue, Options, ResolvedValue};
use crate::locale;
use crate::value::Mf2Value;

/// The `:date` function.
///
/// It shows the date of a date and time, as in `{$due :date length=long}`.
pub struct DateFunction;

/// The `:time` function.
///
/// It shows the time of a date and time, as in `{$start :time precision=second}`.
pub struct TimeFunction;

/// The `:datetime` function.
///
/// It shows a date and its time, as in `{$sent :datetime dateLength=long}`.
pub struct DateTimeFunction;

impl Mf2Function for DateFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        Ok(Box::new(ResolvedDateTime::resolve(
            Kind::Date,
            operand,
            options,
            context,
        )?))
    }
}

impl Mf2Function for TimeFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        Ok(Box::new(ResolvedDateTime::resolve(
            Kind::Time,
            operand,
            options,
            context,
        )?))
    }
}

impl Mf2Function for DateTimeFunction {
    fn call(
        &self,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Box<dyn ResolvedValue>, Mf2Error> {
        Ok(Box::new(ResolvedDateTime::resolve(
            Kind::DateTime,
            operand,
            options,
            context,
        )?))
    }
}

/// Which of the three functions made a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Date,
    Time,
    DateTime,
}

/// What an option of one of the functions sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Fields,
    Length,
    Precision,
    ZoneStyle,
    TimeZone,
    Hour12,
    Calendar,
}

impl Role {
    /// Whether the option overrides what the locale, the value or the application would decide.
    ///
    /// These options may be given through a variable, and they pass on to a later function.
    fn is_override(self) -> bool {
        matches!(self, Self::TimeZone | Self::Hour12 | Self::Calendar)
    }
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Date => "date",
            Self::Time => "time",
            Self::DateTime => "datetime",
        }
    }

    /// What the option `name` sets on this function, when the function has it.
    fn role(self, name: &str) -> Option<Role> {
        Some(match (self, name) {
            (Self::Date, "fields") | (Self::DateTime, "dateFields") => Role::Fields,
            (Self::Date, "length") | (Self::DateTime, "dateLength") => Role::Length,
            (Self::Time, "precision") | (Self::DateTime, "timePrecision") => Role::Precision,
            (Self::Time | Self::DateTime, "timeZoneStyle") => Role::ZoneStyle,
            (Self::Time | Self::DateTime, "hour12") => Role::Hour12,
            (_, "timeZone") => Role::TimeZone,
            (_, "calendar") => Role::Calendar,
            _ => return None,
        })
    }
}

/// The option names that pass from an operand to the function that receives it.
const OVERRIDE_OPTIONS: [&str; 3] = ["timeZone", "hour12", "calendar"];

/// The zone a date and time is shown in.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Zone {
    /// No zone is known: the date and time are as someone would read them off a calendar and a clock.
    Floating,
    /// A fixed distance from UTC, in seconds.
    Offset(i32),
    /// A zone of the time-zone database, such as `America/Toronto`, with its distance from UTC at this time.
    Named { name: String, offset: i32 },
}

/// A date and time as its text gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Parsed {
    local: civil::DateTime,
    /// The distance from UTC in seconds, when the text has one.
    offset: Option<i32>,
}

/// A date and time resolved by `:date`, `:time` or `:datetime`.
#[derive(Debug, Clone)]
pub struct ResolvedDateTime {
    kind: Kind,
    /// The operand as it was given, which a later function reads again.
    source: String,
    /// The date and time on the calendar and clock of `zone`.
    local: civil::DateTime,
    zone: Zone,
    fields: DateFields,
    length: Length,
    precision: TimePrecision,
    /// Whether the zone is shown, and then whether with its long name.
    is_zone_long: Option<bool>,
    is_hour12: Option<bool>,
    calendar: Option<Value>,
    /// The options a later function inherits.
    options: Options,
    locale: Locale,
}

impl ResolvedDateTime {
    fn resolve(
        kind: Kind,
        operand: Option<&dyn ResolvedValue>,
        options: &Options,
        context: &mut Mf2Context<'_>,
    ) -> Result<Self, Mf2Error> {
        let bad_operand = |message: String| Mf2Error::BadOperand {
            function: kind.name().into(),
            message,
        };
        let bad_option = |option: &str, message: String| Mf2Error::BadOption {
            function: kind.name().into(),
            option: option.into(),
            message,
        };

        let Some(operand) = operand else {
            return Err(bad_operand("there is no date or time to show".into()));
        };

        let Mf2Value::String(source) = operand.value() else {
            return Err(bad_operand("a number is not a date or time".into()));
        };

        let parsed = parse(&source)
            .ok_or_else(|| bad_operand(format!("`{source}` is not an ISO 8601 date or time")))?;

        let mut resolved = Self {
            kind,
            source,
            local: parsed.local,
            zone: Zone::Floating,
            fields: DateFields::YMD,
            length: Length::Medium,
            precision: TimePrecision::Minute,
            is_zone_long: None,
            is_hour12: None,
            calendar: None,
            options: Options::new(),
            locale: locale::parse(context.locale),
        };

        // The operand's overrides come first and the expression's own options replace them.
        let inherited = operand
            .options()
            .iter()
            .filter(|(name, _)| OVERRIDE_OPTIONS.contains(name))
            .map(|(name, option)| (name, option.value.clone(), false));
        let own = options
            .iter()
            .map(|(name, option)| (name, option.value.clone(), option.literal));
        let mut time_zone = None;

        for (name, value, is_literal) in inherited.chain(own) {
            let Some(role) = kind.role(name) else {
                continue;
            };

            let text = value.as_display();

            // What decides the shape of the text is for the message to say, where a translator can see it.
            if !role.is_override() && !is_literal {
                context.report(bad_option(
                    name,
                    "the value must be written as a literal".into(),
                ));

                continue;
            }

            let is_understood = match role {
                Role::Fields => read_into(&mut resolved.fields, fields_of(&text)),
                Role::Length => read_into(&mut resolved.length, length_of(&text)),
                Role::Precision => read_into(&mut resolved.precision, precision_of(&text)),
                Role::ZoneStyle => read_into(
                    &mut resolved.is_zone_long,
                    match text.as_str() {
                        "long" => Some(Some(true)),
                        "short" => Some(Some(false)),
                        _ => None,
                    },
                ),
                Role::Hour12 => read_into(
                    &mut resolved.is_hour12,
                    match text.as_str() {
                        "true" => Some(Some(true)),
                        "false" => Some(Some(false)),
                        _ => None,
                    },
                ),
                Role::Calendar => read_into(
                    &mut resolved.calendar,
                    Value::try_from_str(&text)
                        .ok()
                        .filter(|value| CalendarAlgorithm::try_from(value).is_ok())
                        .map(Some),
                ),
                Role::TimeZone => {
                    time_zone = Some(text.clone());

                    true
                }
            };

            if !is_understood {
                context.report(bad_option(name, format!("`{text}` cannot be used here")));

                continue;
            }

            if role.is_override() {
                resolved.options.set(
                    name,
                    OptionValue {
                        value,
                        literal: false,
                    },
                );
            }
        }

        // `input` asks for the zone the value came with.
        let wanted = match time_zone.as_deref() {
            Some("input") if parsed.offset.is_none() => {
                context.report(bad_operand(
                    "`timeZone=input` needs a time with an offset from UTC".into(),
                ));

                context.time_zone
            }
            Some("input") => None,
            Some(name) => Some(name),
            None => context.time_zone,
        };

        match wanted {
            Some(name) => {
                let is_fatal = time_zone.as_deref() == Some(name);

                match resolved.place(parsed, name) {
                    Ok(()) => {}
                    // A zone the message asked for and cannot have leaves nothing right to show.
                    Err(message) if is_fatal => return Err(bad_option("timeZone", message)),
                    // A bad zone from the application is reported, and the time is shown as it came.
                    Err(message) => {
                        context.report(bad_option("timeZone", message));
                        resolved.zone = parsed.offset.map_or(Zone::Floating, Zone::Offset);
                    }
                }
            }
            None => resolved.zone = parsed.offset.map_or(Zone::Floating, Zone::Offset),
        }

        Ok(resolved)
    }

    /// Moves the date and time to the zone `name`, or says why that cannot be done.
    ///
    /// A time that came with no offset is taken to be on the clock of that zone already.
    fn place(&mut self, parsed: Parsed, name: &str) -> Result<(), String> {
        let (zone, is_named) = time_zone(name)?;
        let unreachable =
            |error: jiff::Error| format!("the time cannot be shown in `{name}`: {error}");

        let zoned = match parsed.offset {
            Some(seconds) => Offset::from_seconds(seconds)
                .and_then(|offset| offset.to_timestamp(parsed.local))
                .map_err(unreachable)?
                .to_zoned_datetime(zone),
            None => parsed.local.to_zoned_datetime(zone).map_err(unreachable)?,
        };

        let offset = zoned.offset().seconds();

        self.local = zoned.datetime();
        self.zone = match is_named {
            true => Zone::Named {
                name: name.to_owned(),
                offset,
            },
            false => Zone::Offset(offset),
        };

        Ok(())
    }

    fn failure(&self, error: impl ToString) -> Mf2Error {
        Mf2Error::Function {
            function: self.kind.name().into(),
            message: error.to_string(),
        }
    }
}

impl ResolvedValue for ResolvedDateTime {
    fn value(&self) -> Mf2Value {
        Mf2Value::String(self.source.clone())
    }

    fn options(&self) -> &Options {
        &self.options
    }

    fn format(&self) -> Result<String, Mf2Error> {
        let local = self.local;
        let date = Date::try_new_iso(
            i32::from(local.year()),
            local.month().unsigned_abs(),
            local.day().unsigned_abs(),
        )
        .map_err(|error| self.failure(error))?;
        let time = Time::try_new(
            local.hour().unsigned_abs(),
            local.minute().unsigned_abs(),
            local.second().unsigned_abs(),
            local.subsec_nanosecond().unsigned_abs(),
        )
        .map_err(|error| self.failure(error))?;
        let date_time = DateTime { date, time };

        let mut preferences = DateTimeFormatterPreferences::from(&self.locale);

        if let Some(is_hour12) = self.is_hour12 {
            preferences.hour_cycle = Some(match is_hour12 {
                true => HourCycle::H12,
                false => HourCycle::H23,
            });
        }

        if let Some(calendar) = &self.calendar {
            preferences.calendar_algorithm = CalendarAlgorithm::try_from(calendar).ok();
        }

        let mut builder = FieldSetBuilder::new();
        builder.length = Some(self.length);

        if self.kind != Kind::Time {
            builder.date_fields = Some(self.fields);
        }

        if self.kind != Kind::Date {
            builder.time_precision = Some(self.precision);
        }

        // A zone is shown when the message asks for one and one is known.
        let shown_zone = match (self.kind, self.is_zone_long, &self.zone) {
            (Kind::Date, _, _) | (_, None, _) | (_, _, Zone::Floating) => None,
            (_, Some(is_long), Zone::Offset(offset)) => Some((
                icu_time::TimeZone::UNKNOWN,
                *offset,
                match is_long {
                    true => ZoneStyle::LocalizedOffsetLong,
                    false => ZoneStyle::LocalizedOffsetShort,
                },
            )),
            (_, Some(is_long), Zone::Named { name, offset }) => Some((
                IanaParser::new().parse(match name.eq_ignore_ascii_case("UTC") {
                    true => "Etc/UTC",
                    false => name,
                }),
                *offset,
                match is_long {
                    true => ZoneStyle::SpecificLong,
                    false => ZoneStyle::SpecificShort,
                },
            )),
        };

        let Some((zone, offset, style)) = shown_zone else {
            let fields = builder
                .build_composite_datetime()
                .map_err(|error| self.failure(error))?;
            let formatter = DateTimeFormatter::try_new(preferences, fields)
                .map_err(|error| self.failure(error))?;

            return Ok(formatter.format(&date_time).to_string());
        };

        builder.zone_style = Some(style);

        let fields = builder
            .build_composite()
            .map_err(|error| self.failure(error))?;
        let formatter =
            DateTimeFormatter::try_new(preferences, fields).map_err(|error| self.failure(error))?;
        let zoned = ZonedDateTime {
            date,
            time,
            zone: zone
                .with_offset(UtcOffset::try_from_seconds(offset).ok())
                .at_date_time(date_time),
        };

        Ok(formatter.format(&zoned).to_string())
    }

    fn direction(&self) -> Direction {
        locale::direction(&self.locale)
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

fn fields_of(text: &str) -> Option<DateFields> {
    Some(match text {
        "weekday" => DateFields::E,
        "day-weekday" => DateFields::DE,
        "month-day" => DateFields::MD,
        "month-day-weekday" => DateFields::MDE,
        "year-month-day" => DateFields::YMD,
        "year-month-day-weekday" => DateFields::YMDE,
        _ => return None,
    })
}

fn length_of(text: &str) -> Option<Length> {
    Some(match text {
        "long" => Length::Long,
        "medium" => Length::Medium,
        "short" => Length::Short,
        _ => return None,
    })
}

fn precision_of(text: &str) -> Option<TimePrecision> {
    Some(match text {
        "hour" => TimePrecision::Hour,
        "minute" => TimePrecision::Minute,
        "second" => TimePrecision::Second,
        _ => return None,
    })
}

/// The zone a `timeZone` value names, and whether it is one of the time-zone database.
///
/// An offset such as `-05:00` is a fixed distance from UTC; anything else is looked up by name.
fn time_zone(name: &str) -> Result<(TimeZone, bool), String> {
    if name.eq_ignore_ascii_case("UTC") {
        return Ok((TimeZone::UTC, true));
    }

    if let Some(seconds) = offset_of(name) {
        let offset = Offset::from_seconds(seconds)
            .map_err(|error| format!("`{name}` is not an offset: {error}"))?;

        return Ok((TimeZone::fixed(offset), false));
    }

    TimeZone::get(name)
        .map(|zone| (zone, true))
        .map_err(|error| format!("`{name}` is not a known time zone: {error}"))
}

/// Reads an offset from UTC written as `+HH:MM` or `-HH:MM`, in seconds.
fn offset_of(text: &str) -> Option<i32> {
    let bytes = text.as_bytes();
    let sign = match bytes.first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };

    if bytes.len() != 6 || bytes[3] != b':' {
        return None;
    }

    let hours = two_digits(&bytes[1..3])?;
    let minutes = two_digits(&bytes[4..6])?;

    if hours > 23 || minutes > 59 {
        return None;
    }

    Some(sign * (i32::from(hours) * 3600 + i32::from(minutes) * 60))
}

fn two_digits(bytes: &[u8]) -> Option<i8> {
    match bytes {
        [tens @ b'0'..=b'9', ones @ b'0'..=b'9'] => {
            i8::try_from((tens - b'0') * 10 + (ones - b'0')).ok()
        }
        _ => None,
    }
}

/// Reads a date, or a date and time with an optional offset, as the specification writes them.
///
/// `2006-01-02`, `2006-01-02T15:04:05`, `2006-01-02T15:04:05.250Z` and `2006-01-02T15:04:05-05:00` are read.
/// A date with no time is at midnight.
fn parse(text: &str) -> Option<Parsed> {
    let bytes = text.as_bytes();

    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }

    if !bytes[..4].iter().all(u8::is_ascii_digit) {
        return None;
    }

    let year: i16 = text[..4].parse().ok()?;
    let month = two_digits(&bytes[5..7])?;
    let day = two_digits(&bytes[8..10])?;

    if year == 0 {
        return None;
    }

    if bytes.len() == 10 {
        return Some(Parsed {
            local: civil::DateTime::new(year, month, day, 0, 0, 0, 0).ok()?,
            offset: None,
        });
    }

    if bytes.len() < 19 || bytes[10] != b'T' || bytes[13] != b':' || bytes[16] != b':' {
        return None;
    }

    let hour = two_digits(&bytes[11..13])?;
    let minute = two_digits(&bytes[14..16])?;
    let second = two_digits(&bytes[17..19])?;
    let mut rest = &bytes[19..];
    let mut nanosecond: i32 = 0;

    if let [b'.', after @ ..] = rest {
        let count = after
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();

        if count == 0 || count > 9 {
            return None;
        }

        for index in 0..9 {
            let digit = after
                .get(index)
                .filter(|_| index < count)
                .map_or(0, |byte| byte - b'0');

            nanosecond = nanosecond * 10 + i32::from(digit);
        }

        rest = &after[count..];
    }

    let offset = match rest {
        [] => None,
        [b'Z'] => Some(0),
        _ => Some(offset_of(std::str::from_utf8(rest).ok()?)?),
    };

    Some(Parsed {
        local: civil::DateTime::new(year, month, day, hour, minute, second, nanosecond).ok()?,
        offset,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::format::BidiIsolation;
    use crate::resolver::Mf2Resolver;

    /// Formats `source` with `$d` set to `value`, and returns the text and the errors.
    fn show(locale: &str, source: &str, value: &str) -> (String, Vec<Mf2Error>) {
        show_with(Mf2Resolver::new(), locale, source, value)
    }

    fn show_with(
        resolver: Mf2Resolver,
        locale: &str,
        source: &str,
        value: &str,
    ) -> (String, Vec<Mf2Error>) {
        let message = crate::parse(source).unwrap();
        let variables = HashMap::from([("d".to_owned(), Mf2Value::from(value))]);
        let formatted = resolver
            .with_bidi_isolation(BidiIsolation::None)
            .format_in(&message, &variables, locale);

        (formatted.to_string(), formatted.errors)
    }

    fn text(locale: &str, source: &str, value: &str) -> String {
        let (text, errors) = show(locale, source, value);

        assert_eq!(errors, [], "{source}");

        text
    }

    #[test]
    fn date() {
        assert_eq!(text("en", "{$d :date}", "2006-01-02"), "Jan 2, 2006");
        assert_eq!(
            text("en", "{$d :date length=long}", "2006-01-02T15:04:06"),
            "January 2, 2006"
        );
        assert_eq!(
            text("en", "{$d :date length=short}", "2006-01-02"),
            "1/2/06"
        );
        assert_eq!(
            text("fr-CA", "{$d :date length=long}", "2006-01-02"),
            "2 janvier 2006"
        );
        assert_eq!(
            text("ja", "{$d :date length=long}", "2006-01-02"),
            "2006年1月2日"
        );
    }

    #[test]
    fn date_fields() {
        let show = |fields: &str| {
            text(
                "en",
                &format!("{{$d :date fields={fields} length=long}}"),
                "2006-01-02",
            )
        };

        assert_eq!(show("weekday"), "Monday");
        assert_eq!(show("day-weekday"), "2 Monday");
        assert_eq!(show("month-day"), "January 2");
        assert_eq!(show("month-day-weekday"), "Monday, January 2");
        assert_eq!(show("year-month-day"), "January 2, 2006");
        assert_eq!(show("year-month-day-weekday"), "Monday, January 2, 2006");
    }

    #[test]
    fn time() {
        let value = "2006-01-02T15:04:06";

        assert_eq!(text("en", "{$d :time}", value), "3:04\u{202f}PM");
        assert_eq!(
            text("en", "{$d :time precision=second}", value),
            "3:04:06\u{202f}PM"
        );
        assert_eq!(
            text("en", "{$d :time precision=hour}", value),
            "3\u{202f}PM"
        );
        assert_eq!(text("fr-CA", "{$d :time}", value), "15 h 04");
        assert_eq!(text("en", "{$d :time}", "2006-01-02"), "12:00\u{202f}AM");
    }

    #[test]
    fn hour_cycle() {
        let value = "2006-01-02T15:04:06";

        assert_eq!(text("en", "{$d :time hour12=false}", value), "15:04");
        assert_eq!(
            text("fr-CA", "{$d :time hour12=true}", value),
            "3 h 04\u{202f}p.m."
        );
    }

    #[test]
    fn date_and_time() {
        let value = "2006-01-02T15:04:06";

        assert_eq!(
            text("en", "{$d :datetime}", value),
            "Jan 2, 2006, 3:04\u{202f}PM"
        );
        assert_eq!(
            text(
                "en",
                "{$d :datetime dateLength=long timePrecision=second}",
                value
            ),
            "January 2, 2006 at 3:04:06\u{202f}PM"
        );
        assert_eq!(
            text("ja", "{$d :datetime dateLength=long}", value),
            "2006年1月2日 15:04"
        );
    }

    #[test]
    fn calendar() {
        assert_eq!(
            text(
                "en",
                "{$d :date calendar=buddhist length=long}",
                "2006-01-02"
            ),
            "January 2, 2549 BE"
        );
        assert_eq!(
            text("en", "{$d :date calendar=hebrew length=long}", "2006-01-02"),
            "2 Tevet 5766"
        );
    }

    #[test]
    fn zone_as_given() {
        // With no zone asked for, a time is shown on the clock it was given on.
        let source = "{$d :datetime timeZoneStyle=short}";

        assert_eq!(
            text("en", source, "2006-01-02T15:04:06"),
            "Jan 2, 2006, 3:04\u{202f}PM"
        );
        assert_eq!(
            text("en", source, "2006-01-02T15:04:06-05:00"),
            "Jan 2, 2006, 3:04\u{202f}PM GMT-5"
        );
        assert_eq!(
            text(
                "en",
                "{$d :datetime timeZoneStyle=long}",
                "2006-01-02T15:04:06-05:00"
            ),
            "Jan 2, 2006, 3:04\u{202f}PM GMT-05:00"
        );
    }

    #[test]
    fn zone_conversion() {
        assert_eq!(
            text(
                "en",
                "{$d :datetime timeZone=UTC timeZoneStyle=short}",
                "2006-01-02T15:04:06-05:00"
            ),
            "Jan 2, 2006, 8:04\u{202f}PM UTC"
        );
        assert_eq!(
            text(
                "en",
                "{$d :datetime timeZone=|+09:00| timeZoneStyle=short}",
                "2006-01-02T15:04:06Z"
            ),
            "Jan 3, 2006, 12:04\u{202f}AM GMT+9"
        );
    }

    #[test]
    fn named_zone() {
        let winter = "{$d :datetime timeZone=|America/Toronto| timeZoneStyle=short}";
        let summer = "{$d :datetime timeZone=|America/Toronto| timeZoneStyle=long}";

        // Toronto is five hours behind UTC in winter and four in summer.
        assert_eq!(
            text("en", winter, "2006-01-02T15:04:06Z"),
            "Jan 2, 2006, 10:04\u{202f}AM EST"
        );
        assert_eq!(
            text("en", summer, "2006-07-02T15:04:06Z"),
            "Jul 2, 2006, 11:04\u{202f}AM Eastern Daylight Time"
        );
        assert_eq!(
            text("fr-CA", summer, "2006-07-02T15:04:06Z"),
            "2 juill. 2006, 11 h 04 heure avancée de l’Est"
        );
        // A time with no offset is already on the clock of the zone.
        assert_eq!(
            text("en", summer, "2006-07-02T15:04:06"),
            "Jul 2, 2006, 3:04\u{202f}PM Eastern Daylight Time"
        );
    }

    #[test]
    fn resolver_time_zone() {
        let resolver = || Mf2Resolver::new().with_time_zone("Europe/Paris");
        let (text, errors) = show_with(resolver(), "en", "{$d :time}", "2006-07-02T15:04:06Z");

        assert_eq!((text.as_str(), errors.len()), ("5:04\u{202f}PM", 0));

        // The message's own zone comes before the resolver's.
        let (text, errors) = show_with(
            resolver(),
            "en",
            "{$d :time timeZone=UTC}",
            "2006-07-02T15:04:06Z",
        );

        assert_eq!((text.as_str(), errors.len()), ("3:04\u{202f}PM", 0));

        // A zone the application got wrong is reported, and the time is shown as it came.
        let (text, errors) = show_with(
            Mf2Resolver::new().with_time_zone("Not/AZone"),
            "en",
            "{$d :time}",
            "2006-07-02T15:04:06Z",
        );

        assert_eq!(text, "3:04\u{202f}PM");
        assert!(matches!(errors[..], [Mf2Error::BadOption { .. }]));
    }

    #[test]
    fn unknown_zone() {
        let (text, errors) = show(
            "en",
            "{$d :datetime timeZone=|Not/AZone|}",
            "2006-07-02T15:04:06Z",
        );

        assert_eq!(text, "{$d}");
        assert!(matches!(errors[..], [Mf2Error::BadOption { .. }]));
    }

    #[test]
    fn input_zone() {
        let source = "{$d :datetime timeZone=input timeZoneStyle=short}";

        assert_eq!(
            text("en", source, "2006-07-02T15:04:06+02:00"),
            "Jul 2, 2006, 3:04\u{202f}PM GMT+2"
        );

        let (text, errors) = show("en", source, "2006-07-02T15:04:06");

        assert_eq!(text, "Jul 2, 2006, 3:04\u{202f}PM");
        assert!(matches!(errors[..], [Mf2Error::BadOperand { .. }]));
    }

    #[test]
    fn inherited_zone() {
        let source = ".local $a = {$d :datetime timeZone=UTC} {{{$a :time timeZoneStyle=short}}}";

        assert_eq!(
            text("en", source, "2006-01-02T15:04:06-05:00"),
            "8:04\u{202f}PM UTC"
        );
    }

    #[test]
    fn bad_option() {
        for source in [
            "{$d :date length=huge}",
            "{$d :date calendar=nonsense}",
            "{$d :date fields=day}",
            ".local $length = {long} {{{$d :date length=$length}}}",
        ] {
            let (text, errors) = show("en", source, "2006-01-02");

            assert_eq!(text, "Jan 2, 2006", "{source}");
            assert!(
                matches!(errors[..], [Mf2Error::BadOption { .. }]),
                "{source}"
            );
        }
    }

    #[test]
    fn bad_operand() {
        for value in [
            "horse",
            "2006-02-30",
            "0000-01-01",
            "2006-01-02T25:00:00",
            "2006-01-02 15:04:06",
        ] {
            let (text, errors) = show("en", "{$d :date}", value);

            assert_eq!(text, "{$d}", "{value}");
            assert!(
                matches!(errors[..], [Mf2Error::BadOperand { .. }]),
                "{value}"
            );
        }

        let message = crate::parse("{$d :date}").unwrap();
        let variables = HashMap::from([("d".to_owned(), Mf2Value::from(20060102))]);
        let formatted = Mf2Resolver::new().format(&message, &variables);

        assert!(matches!(
            formatted.errors[..],
            [Mf2Error::BadOperand { .. }]
        ));
    }

    #[test]
    fn parse_literal() {
        let at = |text: &str| parse(text).map(|parsed| (parsed.local.to_string(), parsed.offset));

        assert_eq!(at("2006-01-02"), Some(("2006-01-02T00:00:00".into(), None)));
        assert_eq!(
            at("2006-01-02T15:04:06"),
            Some(("2006-01-02T15:04:06".into(), None))
        );
        assert_eq!(
            at("2006-01-02T15:04:06.25Z"),
            Some(("2006-01-02T15:04:06.25".into(), Some(0)))
        );
        assert_eq!(
            at("2006-01-02T15:04:06-05:30"),
            Some(("2006-01-02T15:04:06".into(), Some(-19_800)))
        );
        assert_eq!(at("2006-01-02T15:04"), None);
        assert_eq!(at("2006-01-02T15:04:06+5"), None);
        assert_eq!(at("2006-01-02T15:04:06."), None);
        assert_eq!(at("2006-1-2"), None);
    }

    #[test]
    fn system_time() {
        use std::time::{Duration, UNIX_EPOCH};

        let message = crate::parse("{$d :datetime timeZone=UTC timePrecision=second}").unwrap();
        let moment = UNIX_EPOCH + Duration::from_secs(1_136_214_246);
        let variables = HashMap::from([("d".to_owned(), Mf2Value::from(moment))]);
        let formatted = Mf2Resolver::new()
            .with_bidi_isolation(BidiIsolation::None)
            .format(&message, &variables);

        assert_eq!(formatted.errors, []);
        assert_eq!(formatted.to_string(), "Jan 2, 2006, 3:04:06\u{202f}PM");
    }
}
