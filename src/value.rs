use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// A value passed to a message as a variable.
#[derive(Debug, Clone, PartialEq)]
pub enum Mf2Value {
    String(String),
    /// A whole number, kept exactly.
    Integer(i128),
    /// A number that may have a fraction.
    Number(f64),
}

impl Mf2Value {
    /// The value as plain text, with no regard for language: digits are not grouped and the decimal mark is a full stop.
    pub fn as_display(&self) -> String {
        self.to_string()
    }
}

impl fmt::Display for Mf2Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(text) => f.write_str(text),
            Self::Integer(n) => write!(f, "{n}"),
            Self::Number(n) => write!(f, "{n}"),
        }
    }
}

impl From<&str> for Mf2Value {
    fn from(text: &str) -> Self {
        Self::String(text.to_owned())
    }
}

impl From<String> for Mf2Value {
    fn from(text: String) -> Self {
        Self::String(text)
    }
}

impl From<f64> for Mf2Value {
    fn from(n: f64) -> Self {
        Self::Number(n)
    }
}

impl From<f32> for Mf2Value {
    fn from(n: f32) -> Self {
        Self::Number(f64::from(n))
    }
}

impl From<SystemTime> for Mf2Value {
    /// A moment in time, as the date and time functions read it: ISO 8601 text in UTC, such as `2006-01-02T15:04:05.000Z`.
    fn from(time: SystemTime) -> Self {
        Self::String(iso_8601(time))
    }
}

/// Writes a moment as an ISO 8601 date and time in UTC, to the millisecond.
fn iso_8601(time: SystemTime) -> String {
    let (mut seconds, mut milliseconds) = match time.duration_since(UNIX_EPOCH) {
        Ok(after) => (
            i64::try_from(after.as_secs()).unwrap_or(i64::MAX),
            i64::from(after.subsec_millis()),
        ),
        Err(before) => {
            let before = before.duration();

            (
                -i64::try_from(before.as_secs()).unwrap_or(i64::MAX),
                -i64::from(before.subsec_millis()),
            )
        }
    };

    if milliseconds < 0 {
        seconds -= 1;
        milliseconds += 1000;
    }

    let days = seconds.div_euclid(86_400);
    let second_of_day = seconds.rem_euclid(86_400);

    // The days are counted from 1 March of year 0, so that a leap day is the last day of its year.
    // Years then repeat in eras of 400, each 146,097 days long.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = match shifted_month < 10 {
        true => shifted_month + 3,
        false => shifted_month - 9,
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);

    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{milliseconds:03}Z",
        second_of_day / 3600,
        second_of_day % 3600 / 60,
        second_of_day % 60
    )
}

macro_rules! from_integer {
    ($($type:ty),*) => {
        $(
            impl From<$type> for Mf2Value {
                fn from(n: $type) -> Self {
                    Self::Integer(i128::from(n))
                }
            }
        )*
    };
}

from_integer!(i8, i16, i32, i64, u8, u16, u32, u64);

impl From<usize> for Mf2Value {
    fn from(n: usize) -> Self {
        // A usize is at most 64 bits wide on every target Rust supports.
        Self::Integer(n as i128)
    }
}

impl From<isize> for Mf2Value {
    fn from(n: isize) -> Self {
        Self::Integer(n as i128)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_display() {
        assert_eq!(Mf2Value::from(42_i32).as_display(), "42");
        assert_eq!(Mf2Value::from(-3_i64).as_display(), "-3");
        assert_eq!(
            Mf2Value::from(u64::MAX).as_display(),
            "18446744073709551615"
        );
    }

    #[test]
    fn number_display() {
        assert_eq!(Mf2Value::Number(1.5).as_display(), "1.5");
        assert_eq!(Mf2Value::Number(-0.25).as_display(), "-0.25");
        assert_eq!(Mf2Value::Number(1.0).as_display(), "1");
        assert_eq!(
            Mf2Value::Number(1e21).as_display(),
            "1000000000000000000000"
        );
    }

    #[test]
    fn system_time() {
        use std::time::Duration;

        let at = |time: SystemTime| Mf2Value::from(time).as_display();

        assert_eq!(at(UNIX_EPOCH), "1970-01-01T00:00:00.000Z");
        assert_eq!(
            at(UNIX_EPOCH + Duration::from_millis(1_136_214_246_250)),
            "2006-01-02T15:04:06.250Z"
        );
        assert_eq!(
            at(UNIX_EPOCH + Duration::from_secs(951_782_400)),
            "2000-02-29T00:00:00.000Z"
        );
        assert_eq!(
            at(UNIX_EPOCH - Duration::from_millis(1)),
            "1969-12-31T23:59:59.999Z"
        );
    }

    #[test]
    fn string_display() {
        assert_eq!(Mf2Value::from("hello").as_display(), "hello");
        assert_eq!(Mf2Value::from(String::from("hello")).as_display(), "hello");
    }
}
