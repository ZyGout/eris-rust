//! ISO 8601 timestamps as sent by Discord, converted to and from Unix milliseconds like
//! JavaScript's `Date.parse` and `Date.prototype.toISOString`.

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(month);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day count since 1970-01-01.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

fn digits(s: &[u8], at: usize, n: usize) -> Option<u32> {
    let part = s.get(at..at + n)?;
    if !part.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(part).ok()?.parse().ok()
}

fn days_in_month(year: i64, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        _ => 28,
    }
}

/// Unix milliseconds of an ISO 8601 timestamp (`2016-04-30T11:18:25.796Z`,
/// `2021-01-01T00:00:00.000000+00:00`, `2021-01-01`). A date without time is UTC midnight.
/// Returns `None` where `Date.parse` returns `NaN`.
pub fn parse_iso8601(text: &str) -> Option<i64> {
    let s = text.trim().as_bytes();
    let year = i64::from(digits(s, 0, 4)?);
    if s.get(4) != Some(&b'-') || s.get(7) != Some(&b'-') {
        return None;
    }
    let month = digits(s, 5, 2)?;
    let day = digits(s, 8, 2)?;
    if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
        return None;
    }
    let mut ms = days_from_civil(year, month, day) * 86_400_000;
    if s.len() == 10 {
        return Some(ms);
    }
    if !matches!(s.get(10), Some(b'T' | b't' | b' ')) {
        return None;
    }
    let hour = digits(s, 11, 2)?;
    if s.get(13) != Some(&b':') {
        return None;
    }
    let minute = digits(s, 14, 2)?;
    let mut i = 16;
    let mut second = 0;
    let mut millis = 0u32;
    if s.get(i) == Some(&b':') {
        second = digits(s, 17, 2)?;
        i = 19;
        if s.get(i) == Some(&b'.') {
            i += 1;
            let start = i;
            while s.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            if i == start {
                return None;
            }
            // Milliseconds from the first three fraction digits (JavaScript truncates the rest).
            let frac = std::str::from_utf8(&s[start..i]).ok()?;
            let three: String = frac.chars().chain("000".chars()).take(3).collect();
            millis = three.parse().ok()?;
        }
    }
    if hour > 24 || minute > 59 || second > 59 || (hour == 24 && (minute, second, millis) != (0, 0, 0)) {
        return None;
    }
    ms += i64::from(hour) * 3_600_000 + i64::from(minute) * 60_000 + i64::from(second) * 1000 + i64::from(millis);
    match s.get(i) {
        Some(b'Z' | b'z') if s.len() == i + 1 => Some(ms),
        Some(sign @ (b'+' | b'-')) => {
            let oh = digits(s, i + 1, 2)?;
            let (om, end) = if s.get(i + 3) == Some(&b':') {
                (digits(s, i + 4, 2)?, i + 6)
            } else {
                (digits(s, i + 3, 2)?, i + 5)
            };
            if end != s.len() || oh > 23 || om > 59 {
                return None;
            }
            let offset = i64::from(oh) * 3_600_000 + i64::from(om) * 60_000;
            Some(if *sign == b'+' { ms - offset } else { ms + offset })
        }
        // Without a zone, JavaScript reads a date-time as local time; Discord always sends a zone,
        // and the port reads a zoneless date-time as UTC so that results do not depend on the
        // machine.
        None => Some(ms),
        _ => None,
    }
}

/// `Date.prototype.toISOString` of Unix milliseconds: `2016-04-30T11:18:25.796Z`.
pub fn to_iso8601(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let rem = ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let (h, m, s, milli) = (rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.{milli:03}Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_discord_timestamps() {
        assert_eq!(parse_iso8601("2016-04-30T11:18:25.796Z"), Some(1462015105796));
        assert_eq!(parse_iso8601("2016-04-30T11:18:25.796000+00:00"), Some(1462015105796));
        assert_eq!(parse_iso8601("2016-04-30T13:18:25.796+02:00"), Some(1462015105796));
        assert_eq!(parse_iso8601("2016-04-30T09:18:25.796-0200"), Some(1462015105796));
        assert_eq!(parse_iso8601("2021-01-01T00:00:00+00:00"), Some(1609459200000));
        assert_eq!(parse_iso8601("2021-01-01"), Some(1609459200000));
        assert_eq!(parse_iso8601("2024-02-29T12:00:00Z"), Some(1709208000000));
        assert_eq!(parse_iso8601("1970-01-01T00:00:00.9Z"), Some(900));
    }

    #[test]
    fn writes_like_to_iso_string() {
        assert_eq!(to_iso8601(1462015105796), "2016-04-30T11:18:25.796Z");
        assert_eq!(to_iso8601(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(to_iso8601(1709208000000), "2024-02-29T12:00:00.000Z");
        for ms in [0, 1, 951782400000, 4102444800000] {
            assert_eq!(parse_iso8601(&to_iso8601(ms)), Some(ms));
        }
    }

    #[test]
    fn rejects_what_date_parse_rejects() {
        for bad in [
            "",
            "not a date",
            "2021-13-01",
            "2021-02-30T00:00:00Z",
            "2021-01-01T25:00:00Z",
            "2021-01-01T00:00:00.Z",
            "2021-01-01T00:00:00+5",
        ] {
            assert_eq!(parse_iso8601(bad), None, "{bad}");
        }
    }
}
