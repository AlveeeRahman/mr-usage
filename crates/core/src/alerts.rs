//! When to notify the user that a provider is running out.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::level::Level;
use crate::poller::SnapshotView;

/// Off until the user turns it on: a system may keep notifications it has
/// shown, and this app otherwise leaves nothing behind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Alerts {
    #[default]
    Off,
    /// Low, and again when it is nearly out.
    Low,
    /// Only when it is nearly out.
    Critical,
}

impl Alerts {
    fn wants(self, level: Level) -> bool {
        match self {
            Self::Off => false,
            Self::Low => level >= Level::Low,
            Self::Critical => level == Level::Critical,
        }
    }
}

struct Seen {
    level: Level,
    remaining: Option<u64>,
    /// What was left when the level last rose.
    risen_at: Option<u64>,
}

/// Remembers each provider's last level, so one crossing gives one notice.
#[derive(Default)]
pub struct Watch {
    pub alerts: Alerts,
    seen: HashMap<&'static str, Seen>,
}

impl Watch {
    pub fn new(alerts: Alerts) -> Self {
        Self {
            alerts,
            seen: HashMap::new(),
        }
    }

    /// A new reading and its level, `None` when there was nothing to judge
    /// by. Returns the level if this reading is the one that crossed the line.
    /// The first reading never is: the window has just opened, or the key was
    /// just added, and the card is in front of the user.
    pub fn see(&mut self, id: &'static str, reading: &SnapshotView, level: Option<Level>) -> Option<Level> {
        let remaining = reading.remaining;
        let Some(before) = self.seen.get_mut(id) else {
            // A balance has no level in its first hours, and one that turns
            // out low after them is news.
            let level = level.unwrap_or(Level::Ok);
            self.seen.insert(
                id,
                Seen {
                    level,
                    remaining,
                    risen_at: remaining,
                },
            );
            return None;
        };
        // A balance goes by its pace, and a quiet night makes that slower. That
        // is no recovery, so the same shortage is not told again the next
        // morning. After a top-up it starts over, and also at half of what was
        // left then: one busy hour must not be the last word for weeks.
        let is_balance = remaining.is_some() && reading.limit.is_none_or(|l| l == 0);
        let topped_up = remaining > before.risen_at;
        let halved = remaining.zip(before.risen_at).is_some_and(|(now, then)| now <= then / 2);
        let level = match level {
            Some(level) if !is_balance || topped_up || halved => level,
            Some(level) => level.max(before.level),
            // The top-up counts even when there is no pace to judge it by yet.
            None if is_balance && topped_up => Level::Ok,
            None => before.level,
        };
        let ran_out = is_balance && remaining == Some(0) && before.remaining != Some(0);
        let worse = level > before.level || ran_out;
        let risen_at = if level > before.level || topped_up {
            remaining
        } else {
            before.risen_at
        };
        *before = Seen {
            level,
            remaining,
            risen_at,
        };
        (worse && self.alerts.wants(level)).then_some(level)
    }

    /// The key is gone. The next one may belong to another account.
    pub fn forget(&mut self, id: &str) {
        self.seen.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(remaining: u64, limit: Option<u64>) -> SnapshotView {
        SnapshotView {
            unit: crate::provider::Unit::Credits,
            remaining: Some(remaining),
            limit,
            period_end_ms: None,
            taken_at_ms: 0,
            spent: None,
            spend_per_hour: None,
            extra: Vec::new(),
        }
    }

    /// A quota, whose level goes by what is left of it.
    fn quota(w: &mut Watch, id: &'static str, level: Level) -> Option<Level> {
        w.see(id, &reading(1, Some(100)), Some(level))
    }

    #[test]
    fn each_crossing_is_told_once() {
        let mut w = Watch::new(Alerts::Low);
        assert_eq!(quota(&mut w, "a", Level::Ok), None);
        assert_eq!(quota(&mut w, "a", Level::Low), Some(Level::Low));
        assert_eq!(quota(&mut w, "a", Level::Low), None);
        assert_eq!(quota(&mut w, "a", Level::Critical), Some(Level::Critical));
        // A new period, then low again.
        assert_eq!(quota(&mut w, "a", Level::Ok), None);
        assert_eq!(quota(&mut w, "a", Level::Low), Some(Level::Low));
    }

    #[test]
    fn a_balance_is_told_again_only_after_a_top_up() {
        let mut w = Watch::new(Alerts::Low);
        let mut see = |remaining, level| w.see("a", &reading(remaining, None), level);
        assert_eq!(see(1000, None), None);
        assert_eq!(see(900, Some(Level::Low)), Some(Level::Low));
        // A quiet night, midnight, and a busy morning.
        assert_eq!(see(900, Some(Level::Ok)), None);
        assert_eq!(see(900, None), None);
        assert_eq!(see(850, Some(Level::Low)), None);
        assert_eq!(see(300, Some(Level::Critical)), Some(Level::Critical));
        assert_eq!(see(250, Some(Level::Low)), None);
        assert_eq!(see(200, Some(Level::Critical)), None);
        // A top-up overnight, before there is a pace to judge it by.
        assert_eq!(see(5000, None), None);
        assert_eq!(see(4900, Some(Level::Ok)), None);
        assert_eq!(see(900, Some(Level::Low)), Some(Level::Low));
    }

    #[test]
    fn one_busy_hour_is_not_the_last_word() {
        let mut w = Watch::new(Alerts::Critical);
        let mut see = |remaining, level| w.see("a", &reading(remaining, None), Some(level));
        assert_eq!(see(10_000, Level::Ok), None);
        assert_eq!(see(9_000, Level::Critical), Some(Level::Critical));
        assert_eq!(see(8_000, Level::Ok), None);
        assert_eq!(see(7_000, Level::Critical), None);
        // Half of what was left then: it is judged afresh.
        assert_eq!(see(4_400, Level::Ok), None);
        assert_eq!(see(900, Level::Critical), Some(Level::Critical));
        // And nothing left is always told, once.
        assert_eq!(see(0, Level::Critical), Some(Level::Critical));
        assert_eq!(see(0, Level::Critical), None);
    }

    #[test]
    fn a_small_refund_is_not_a_top_up() {
        let mut w = Watch::new(Alerts::Critical);
        let mut see = |remaining, level| w.see("a", &reading(remaining, None), Some(level));
        assert_eq!(see(10_000, Level::Ok), None);
        assert_eq!(see(9_900, Level::Critical), Some(Level::Critical));
        assert_eq!(see(9_700, Level::Critical), None);
        // Ten back for a job that failed, in a quiet hour.
        assert_eq!(see(9_710, Level::Ok), None);
        assert_eq!(see(9_500, Level::Critical), None);
    }

    #[test]
    fn the_first_reading_is_never_told() {
        let mut w = Watch::new(Alerts::Low);
        assert_eq!(quota(&mut w, "a", Level::Critical), None);
        assert_eq!(quota(&mut w, "b", Level::Critical), None);
        quota(&mut w, "a", Level::Ok);
        w.forget("a");
        assert_eq!(quota(&mut w, "a", Level::Critical), None);
    }

    #[test]
    fn the_setting_decides_which_crossings_count() {
        for (alerts, low, critical) in [
            (Alerts::Off, None, None),
            (Alerts::Low, Some(Level::Low), Some(Level::Critical)),
            (Alerts::Critical, None, Some(Level::Critical)),
        ] {
            let mut w = Watch::new(alerts);
            quota(&mut w, "a", Level::Ok);
            assert_eq!(quota(&mut w, "a", Level::Low), low);
            assert_eq!(quota(&mut w, "a", Level::Critical), critical);
        }
        assert_eq!(Alerts::default(), Alerts::Off);
    }
}
