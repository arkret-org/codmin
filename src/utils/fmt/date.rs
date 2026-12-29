/// Format an epoch-millisecond timestamp for display. Rendered in the
/// browser's **local** timezone (matching [`format_iso_datetime`]) so two
/// time columns on the same page can't silently differ by the UTC offset.
pub fn format_timestamp(ts_ms: u64) -> String {
    if ts_ms == 0 {
        return "-".to_string();
    }
    i64::try_from(ts_ms)
        .ok()
        .and_then(|millis| arkret_canonical::Timestamp::from_millisecond(millis).ok())
        .and_then(|dt| dt.to_zoned_datetime(jiff::tz::TimeZone::system()).ok())
        .map(local_time)
        .unwrap_or_else(|| "-".to_string())
}

fn local_time(dt: jiff::ZonedDateTime) -> String {
    match crate::utils::i18n::current_language() {
        crate::utils::i18n::Language::ZhCn => dt.strftime("%Y年%m月%d日 %H:%M:%S%.3f").to_string(),
        crate::utils::i18n::Language::En => dt.strftime("%b %-d, %Y, %-I:%M:%S%.3f %p").to_string(),
    }
}

pub fn format_iso_datetime(value: &str) -> String {
    if value.trim().is_empty() {
        return "-".to_string();
    }

    let parsed = value
        .parse::<arkret_canonical::Timestamp>()
        .and_then(|dt| dt.to_zoned_datetime(jiff::tz::TimeZone::system()))
        .or_else(|_| {
            format!("{value}Z")
                .parse::<arkret_canonical::Timestamp>()
                .and_then(|dt| dt.to_zoned_datetime(jiff::tz::TimeZone::system()))
        });

    match parsed {
        Ok(dt) => local_time(dt),
        Err(_) => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_time_retains_millis_in_both_columns() {
        assert_eq!(
            format_timestamp(1234),
            format_iso_datetime("1970-01-01T00:00:01.234Z")
        );
        assert!(format_timestamp(1234).contains(".234"));
        assert_eq!(format_timestamp(u64::MAX), "-");
    }
}
