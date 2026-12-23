//! How close a provider is to running out. The badge on a card, the order of
//! the summary and the notifications all go by this one answer.

use serde::Serialize;

use crate::poller::{Point, SnapshotView};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    #[default]
    Ok,
    Low,
    Critical,
}

const HOUR_MS: i64 = 60 * 60 * 1000;
/// Fewer readings than this say nothing about a whole day.
const MIN_PACE_MS: i64 = HOUR_MS / 3;

impl Level {
    /// A quota is low under 20 percent and critical under 5. A balance goes
    /// by how long it lasts at this pace: under three days, under one. Spend
    /// against a cap reads the other way round, from 80 and 95 percent. A
    /// reading with nothing to measure against is never low.
    pub fn of(latest: &SnapshotView, history: &[Point]) -> Self {
        let limit = latest.limit.filter(|l| *l > 0);
        match (latest.remaining, latest.spent, limit) {
            (Some(remaining), _, Some(limit)) => {
                let (part, whole) = (u128::from(remaining) * 100, u128::from(limit));
                Self::when(part < whole * 5, part < whole * 20)
            }
            (Some(0), _, None) => Self::Critical,
            (Some(remaining), _, None) => match pace_per_day(latest, history) {
                Some(per_day) => Self::when(u128::from(remaining) < per_day, u128::from(remaining) < per_day.saturating_mul(3)),
                None => Self::Ok,
            },
            (None, Some(spent), Some(limit)) => {
                let (part, whole) = (u128::from(spent) * 100, u128::from(limit));
                Self::when(part >= whole * 95, part >= whole * 80)
            }
            (None, _, _) => Self::Ok,
        }
    }

    fn when(critical: bool, low: bool) -> Self {
        if critical {
            Self::Critical
        } else if low {
            Self::Low
        } else {
            Self::Ok
        }
    }
}

/// The vendor's own rate when it has one, else the drop over today's readings.
fn pace_per_day(latest: &SnapshotView, history: &[Point]) -> Option<u128> {
    if let Some(rate) = latest.spend_per_hour.filter(|r| *r > 0) {
        return Some(u128::from(rate) * 24);
    }
    let mut counted = history.iter().filter_map(|p| p.remaining.map(|r| (p.t, r)));
    let first = counted.next()?;
    let last = counted.next_back()?;
    let (span, drop) = (last.0 - first.0, first.1.checked_sub(last.1)?);
    if span <= MIN_PACE_MS || drop == 0 {
        return None;
    }
    Some(u128::from(drop) * u128::from((24 * HOUR_MS).unsigned_abs()) / u128::from(span.unsigned_abs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Unit;

    fn reading(remaining: Option<u64>, limit: Option<u64>, spent: Option<u64>, rate: Option<u64>) -> SnapshotView {
        SnapshotView {
            taken_at_ms: 0,
            unit: Unit::Credits,
            remaining,
            limit,
            period_end_ms: None,
            spent,
            spend_per_hour: rate,
            extra: Vec::new(),
        }
    }

    #[test]
    fn a_quota_goes_by_what_is_left_of_it() {
        for (remaining, want) in [
            (0, Level::Critical),
            (49, Level::Critical),
            (50, Level::Low),
            (199, Level::Low),
            (200, Level::Ok),
        ] {
            assert_eq!(
                Level::of(&reading(Some(remaining), Some(1000), None, None), &[]),
                want,
                "{remaining}"
            );
        }
        assert_eq!(Level::of(&reading(Some(u64::MAX), Some(u64::MAX), None, None), &[]), Level::Ok);
    }

    #[test]
    fn a_balance_goes_by_how_long_it_lasts() {
        // 10 an hour is 240 a day.
        for (remaining, want) in [
            (0, Level::Critical),
            (239, Level::Critical),
            (240, Level::Low),
            (719, Level::Low),
            (720, Level::Ok),
        ] {
            assert_eq!(Level::of(&reading(Some(remaining), None, None, Some(10)), &[]), want, "{remaining}");
        }
        // The same pace, read from the day's own numbers.
        let day = |t: i64, remaining| Point { t, remaining };
        let history = [day(0, Some(300)), day(HOUR_MS, None), day(2 * HOUR_MS, Some(280))];
        assert_eq!(Level::of(&reading(Some(280), None, None, None), &history), Level::Low);
        // A top-up, a single reading and ten minutes of readings show no pace.
        for history in [
            &[day(0, Some(5)), day(HOUR_MS, Some(280))][..],
            &[day(0, Some(280))],
            &[day(0, Some(300)), day(HOUR_MS / 6, Some(280))],
            &[],
        ] {
            assert_eq!(Level::of(&reading(Some(280), None, None, None), history), Level::Ok);
        }
    }

    #[test]
    fn spend_goes_by_its_cap() {
        for (spent, want) in [
            (0, Level::Ok),
            (799, Level::Ok),
            (800, Level::Low),
            (950, Level::Critical),
            (2000, Level::Critical),
        ] {
            assert_eq!(Level::of(&reading(None, Some(1000), Some(spent), None), &[]), want, "{spent}");
        }
        assert_eq!(Level::of(&reading(None, None, Some(9), None), &[]), Level::Ok);
        assert_eq!(Level::of(&reading(None, Some(0), Some(9), None), &[]), Level::Ok);
        assert_eq!(Level::of(&reading(None, None, None, None), &[]), Level::Ok);
    }
}
