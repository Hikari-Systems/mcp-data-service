use chrono::{DateTime, Duration, Utc};

/// The instant `ms` milliseconds ago. `ms` comes from the caller, so it is clamped instead of
/// overflowing: a negative one means now, one reaching past 1970 means 1970.
pub fn cutoff(ms: i64) -> DateTime<Utc> {
    Duration::try_milliseconds(ms.max(0))
        .and_then(|d| Utc::now().checked_sub_signed(d))
        .unwrap_or(DateTime::UNIX_EPOCH)
        .max(DateTime::UNIX_EPOCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cutoff_takes_any_value() {
        assert_eq!(cutoff(i64::MAX), DateTime::UNIX_EPOCH);
        assert!((Utc::now() - cutoff(i64::MIN)).num_seconds() < 5);
        assert!((59..=61).contains(&(Utc::now() - cutoff(60_000)).num_seconds()));
    }
}
