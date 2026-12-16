//! Time conversions.

/// .NET ticks (100 ns since 0001-01-01 UTC) at the Unix epoch.
const TICKS_AT_UNIX_EPOCH: i64 = 621_355_968_000_000_000;

/// Converts .NET `DateTime` ticks, as stored by osu!stable, to Unix milliseconds.
/// Returns `None` for zero or pre-1970 values, which osu! uses for "never".
pub fn ticks_to_unix_ms(ticks: i64) -> Option<i64> {
    if ticks <= TICKS_AT_UNIX_EPOCH {
        return None;
    }
    Some((ticks - TICKS_AT_UNIX_EPOCH) / 10_000)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn converts() {
        assert_eq!(ticks_to_unix_ms(TICKS_AT_UNIX_EPOCH + 10_000), Some(1));
        assert_eq!(ticks_to_unix_ms(0), None);
        // 2021-01-01T00:00:00Z
        assert_eq!(ticks_to_unix_ms(637_450_560_000_000_000), Some(1_609_459_200_000));
    }
}
