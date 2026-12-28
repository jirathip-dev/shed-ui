use jiff::civil::{Date, Time, Weekday};
use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ToSpan as _, Zoned};
use shed_ui_core::FOREVER;

use crate::Error;

const DAYS: [(&str, Weekday); 7] = [
    ("monday", Weekday::Monday),
    ("tuesday", Weekday::Tuesday),
    ("wednesday", Weekday::Wednesday),
    ("thursday", Weekday::Thursday),
    ("friday", Weekday::Friday),
    ("saturday", Weekday::Saturday),
    ("sunday", Weekday::Sunday),
];

const SHORT: [(&str, &str); 3] = [("tues", "tuesday"), ("thur", "thursday"), ("thurs", "thursday")];

fn length(said: &str) -> Option<Span> {
    let said = said.strip_prefix("in ").unwrap_or(said).trim();
    let cut = said.find(|c: char| !c.is_ascii_digit())?;
    let (count, unit) = said.split_at(cut);
    let count: i64 = count.parse().ok().filter(|n| (1..=100_000).contains(n))?;
    match unit.trim() {
        "m" | "min" | "mins" | "minute" | "minutes" => Some(count.minutes()),
        "h" | "hour" | "hours" => Some(count.hours()),
        "d" | "day" | "days" => Some(count.days()),
        "w" | "week" | "weeks" => Some(count.weeks()),
        "month" | "months" => Some(count.months()),
        _ => None,
    }
}

fn clock(said: &str) -> Option<Time> {
    let said = said.trim();
    let half = [("am", 0), ("pm", 12)].into_iter().find(|(end, _)| said.ends_with(end));
    let digits = half.map_or(said, |(end, _)| said.trim_end_matches(end)).trim();
    let (hour, minute) = digits.split_once(':').unwrap_or((digits, "0"));
    let (hour, minute): (i8, i8) = (hour.parse().ok()?, minute.parse().ok()?);
    let hour = match half {
        Some((_, more)) if (1..=12).contains(&hour) => hour % 12 + more,
        Some(_) => return None,
        None => hour,
    };
    Time::new(hour, minute, 0, 0).ok()
}

fn day(said: &str, today: Date) -> Option<Date> {
    match said {
        "today" => return Some(today),
        "tomorrow" => return today.tomorrow().ok(),
        _ => {}
    }
    let named = DAYS
        .iter()
        .find(|(whole, _)| *whole == said || whole.get(..3) == Some(said) || SHORT.contains(&(said, *whole)));
    match named {
        Some((_, weekday)) => today.nth_weekday(1, *weekday).ok(),
        None => said.parse().ok(),
    }
}

fn point(said: &str, now: &Zoned) -> Option<Zoned> {
    let today = now.date();
    let (first, rest) = said.split_once(' ').unwrap_or((said, ""));
    let (date, time) = match day(first, today) {
        Some(date) if rest.is_empty() => (date, Time::constant(9, 0, 0, 0)),
        Some(date) => (date, clock(rest.strip_prefix("at ").unwrap_or(rest))?),
        None => {
            let time = clock(said.strip_prefix("at ").unwrap_or(said))?;
            let late = time <= now.time();
            (if late { today.tomorrow().ok()? } else { today }, time)
        }
    };
    date.to_datetime(time).to_zoned(now.time_zone().clone()).ok()
}

pub fn read(said: &str, now: &Zoned) -> Result<u64, Error> {
    let said = said.trim().to_lowercase();
    if said.is_empty() {
        return Ok(FOREVER);
    }
    let at = match length(&said) {
        Some(span) => now.checked_add(span).ok(),
        None => point(&said, now),
    };
    let ahead = at.filter(|at| at > now).map(|at| at.timestamp().as_second());
    ahead
        .and_then(|at| u64::try_from(at).ok())
        .ok_or_else(|| Error("Write a time ahead, such as 3 hours, tomorrow 9:00 or friday".into()))
}

/// When the day of `now` began here.
pub fn today(now: u64) -> u64 {
    let at = i64::try_from(now).ok().and_then(|n| Timestamp::from_second(n).ok());
    let day = at.and_then(|at| at.to_zoned(TimeZone::system()).start_of_day().ok());
    day.and_then(|d| u64::try_from(d.timestamp().as_second()).ok())
        .unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_say_when_in_many_ways() {
        let now: Zoned = "2030-01-02T10:00:00[UTC]".parse().unwrap();
        for (said, is) in [
            ("3 hours", "2030-01-02T13:00:00[UTC]"),
            ("in 45min", "2030-01-02T10:45:00[UTC]"),
            ("2 weeks", "2030-01-16T10:00:00[UTC]"),
            ("Tomorrow 9:30", "2030-01-03T09:30:00[UTC]"),
            ("tomorrow at 9pm", "2030-01-03T21:00:00[UTC]"),
            ("Thurs 9:00", "2030-01-03T09:00:00[UTC]"),
            ("friday", "2030-01-04T09:00:00[UTC]"),
            ("Wednesday 12 am", "2030-01-09T00:00:00[UTC]"),
            ("9:00", "2030-01-03T09:00:00[UTC]"),
            ("at 17", "2030-01-02T17:00:00[UTC]"),
            ("2030-02-01 14:30", "2030-02-01T14:30:00[UTC]"),
        ] {
            let is: Zoned = is.parse().unwrap();
            assert_eq!(
                read(said, &now).ok(),
                u64::try_from(is.timestamp().as_second()).ok(),
                "{said}"
            );
        }
        assert_eq!(read(" ", &now).ok(), Some(FOREVER));
    }

    #[test]
    fn what_is_past_or_unclear_is_refused() {
        let now: Zoned = "2030-01-02T10:00:00[UTC]".parse().unwrap();
        for said in [
            "today 9:00",
            "2029-01-01",
            "soon",
            "0 days",
            "13pm",
            "25:00",
            "friday noonish",
            "money",
            "sundayish",
            "mo",
            "monda",
        ] {
            assert!(read(said, &now).is_err(), "{said}");
        }
    }
}
