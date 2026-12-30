//! Numbers, times, and dates as short texts.

/// 3725 -> "1h 02m"
pub fn duration(secs: u32) -> String {
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{m}m")
        } else {
            format!("{m}m {s}s")
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        format!("{h}h {m:02}m")
    }
}

/// 2440 -> "40m", without the seconds that nobody needs for a whole day.
pub fn rough_duration(secs: u32) -> String {
    match secs {
        0 => "0".to_string(),
        1..60 => "<1m".to_string(),
        _ => duration(secs / 60 * 60),
    }
}

/// 12345 -> "12.3k"
pub fn compact(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 10_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// Short weekday name of a `YYYY-MM-DD` date.
pub fn weekday(date: &str) -> String {
    date.parse::<chrono::NaiveDate>()
        .map(|d| d.format("%a").to_string())
        .unwrap_or_default()
}

/// "2026-12-29" -> "Dec 29"
pub fn short_date(date: &str) -> String {
    date.parse::<chrono::NaiveDate>()
        .map(|d| d.format("%b %-d").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_stay_short() {
        assert_eq!(duration(59), "59s");
        assert_eq!(duration(125), "2m 5s");
        assert_eq!(duration(3725), "1h 02m");
        assert_eq!(rough_duration(0), "0");
        assert_eq!(rough_duration(59), "<1m");
        assert_eq!(rough_duration(2440), "40m");
        assert_eq!(rough_duration(3725), "1h 02m");
        assert_eq!(compact(9_999), "9999");
        assert_eq!(compact(12_345), "12.3k");
        assert_eq!(weekday("2026-12-29"), "Tue");
        assert_eq!(short_date("2026-12-05"), "Dec 5");
    }
}
