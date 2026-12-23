//! How close a provider is to running out. The badge on a card, the order of
//! the summary and the notifications all go by this one answer.

use serde::Serialize;

use crate::poller::{Point, SnapshotView};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Ok,
    Low,
    Critical,
}

const HOUR_MS: i64 = 60 * 60 * 1000;
/// Fewer readings than this say nothing about a whole day.
const MIN_PACE_MS: i64 = 2 * HOUR_MS;

impl Level {
    /// A quota is low under 20 percent and critical under 5. A balance goes
    /// by how long it lasts at this pace: under three days, under one. Spend
    /// against a cap reads the other way round, from 80 and 95 percent.
    /// `None` when there is nothing to judge by, which is not the same as
    /// having plenty: a balance has no pace in the first hours of a day.
    pub fn of(latest: &SnapshotView, history: &[Point]) -> Option<Self> {
        let limit = latest.limit.filter(|l| *l > 0);
        match (latest.remaining, latest.spent, limit) {
            (Some(remaining), _, Some(limit)) => {
                let (part, whole) = (u128::from(remaining) * 100, u128::from(limit));
                Some(Self::when(part < whole * 5, part < whole * 20))
            }
            (Some(0), _, None) => Some(Self::Critical),
            (Some(remaining), _, None) => {
                let (left, per_day) = (u128::from(remaining), pace_per_day(latest, history)?);
                Some(Self::when(left < per_day, left < per_day.saturating_mul(3)))
            }
            (None, Some(spent), Some(limit)) => {
                let (part, whole) = (u128::from(spent) * 100, u128::from(limit));
                Some(Self::when(part >= whole * 95, part >= whole * 80))
            }
            (None, _, _) => None,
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

/// The vendor's own rate when it has one, else what was used over today's
/// readings. Every drop counts and a top-up does not, so buying credits in the
/// middle of the day does not hide how fast they go.
fn pace_per_day(latest: &SnapshotView, history: &[Point]) -> Option<u128> {
    if let Some(rate) = latest.spend_per_hour.filter(|r| *r > 0) {
        return Some(u128::from(rate) * 24);
    }
    let counted: Vec<(i64, u64)> = history.iter().filter_map(|p| p.remaining.map(|r| (p.t, r))).collect();
    let span = counted.last()?.0 - counted.first()?.0;
    if span < MIN_PACE_MS {
        return None;
    }
    let used: u128 = counted.windows(2).map(|w| u128::from(w[0].1.saturating_sub(w[1].1))).sum();
    // Rounded up, or a slow leak from a small balance would read as none.
    Some((used * u128::from((24 * HOUR_MS).unsigned_abs())).div_ceil(u128::from(span.unsigned_abs())))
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
                Some(want),
                "{remaining}"
            );
        }
        assert_eq!(
            Level::of(&reading(Some(u64::MAX), Some(u64::MAX), None, None), &[]),
            Some(Level::Ok)
        );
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
            assert_eq!(
                Level::of(&reading(Some(remaining), None, None, Some(10)), &[]),
                Some(want),
                "{remaining}"
            );
        }
        // The same pace, read from the day's own numbers.
        let at = |t: i64, remaining| Point { t, remaining };
        let history = [at(0, Some(300)), at(HOUR_MS, None), at(2 * HOUR_MS, Some(280))];
        assert_eq!(Level::of(&reading(Some(280), None, None, None), &history), Some(Level::Low));
        // 890 used in 9 hours, with a top-up on the way.
        let history = [at(0, Some(100)), at(HOUR_MS, Some(1000)), at(9 * HOUR_MS, Some(110))];
        assert_eq!(Level::of(&reading(Some(110), None, None, None), &history), Some(Level::Critical));
        // Nothing used all morning.
        let history = [at(0, Some(5)), at(3 * HOUR_MS, Some(5))];
        assert_eq!(Level::of(&reading(Some(5), None, None, None), &history), Some(Level::Ok));
        // A single reading, and a busy first half hour, show no pace.
        for history in [&[at(0, Some(600))][..], &[at(0, Some(600)), at(HOUR_MS / 2, Some(580))], &[]] {
            assert_eq!(Level::of(&reading(Some(580), None, None, None), history), None);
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
            assert_eq!(Level::of(&reading(None, Some(1000), Some(spent), None), &[]), Some(want), "{spent}");
        }
        assert_eq!(Level::of(&reading(None, None, Some(9), None), &[]), None);
        assert_eq!(Level::of(&reading(None, Some(0), Some(9), None), &[]), None);
        assert_eq!(Level::of(&reading(None, None, None, None), &[]), None);
    }
}
