/// Format an epoch-millisecond timestamp for display. Rendered in the
/// browser's **local** timezone (matching [`format_iso_datetime`]) so two
/// time columns on the same page can't silently differ by the UTC offset.
pub fn format_timestamp(ts_ms: u64) -> String {
    if ts_ms == 0 {
        return "-".to_string();
    }
    let secs = (ts_ms / 1000) as i64;
    arkret_canonical::Timestamp::from_parts(secs, 0)
        .and_then(|dt| dt.to_zoned_datetime(jiff::tz::TimeZone::system()).ok())
        .map(|dt| dt.strftime("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_else(|| "-".to_string())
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
        Ok(dt) => match crate::utils::i18n::current_language() {
            crate::utils::i18n::Language::ZhCn => dt.strftime("%Y年%m月%d日 %H:%M:%S").to_string(),
            crate::utils::i18n::Language::En => dt.strftime("%b %-d, %Y, %-I:%M:%S %p").to_string(),
        },
        Err(_) => value.to_string(),
    }
}
