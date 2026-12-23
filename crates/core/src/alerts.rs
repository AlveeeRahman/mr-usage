//! When to notify the user that a provider is running out.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::level::Level;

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

/// Remembers each provider's last level, so one crossing gives one notice.
#[derive(Default)]
pub struct Watch {
    pub alerts: Alerts,
    levels: HashMap<&'static str, Level>,
}

impl Watch {
    pub fn new(alerts: Alerts) -> Self {
        Self {
            alerts,
            levels: HashMap::new(),
        }
    }

    /// A new reading. Returns its level if this is the one that crossed the
    /// line. The first reading never is: the window has just opened, or the
    /// key was just added, and the card is in front of the user.
    pub fn see(&mut self, id: &'static str, level: Level) -> Option<Level> {
        let before = self.levels.insert(id, level)?;
        (level > before && self.alerts.wants(level)).then_some(level)
    }

    /// The key is gone. The next one may belong to another account.
    pub fn forget(&mut self, id: &str) {
        self.levels.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_crossing_is_told_once() {
        let mut w = Watch::new(Alerts::Low);
        assert_eq!(w.see("a", Level::Ok), None);
        assert_eq!(w.see("a", Level::Low), Some(Level::Low));
        assert_eq!(w.see("a", Level::Low), None);
        assert_eq!(w.see("a", Level::Critical), Some(Level::Critical));
        // A top-up, then low again.
        assert_eq!(w.see("a", Level::Ok), None);
        assert_eq!(w.see("a", Level::Low), Some(Level::Low));
    }

    #[test]
    fn the_first_reading_is_never_told() {
        let mut w = Watch::new(Alerts::Low);
        assert_eq!(w.see("a", Level::Critical), None);
        assert_eq!(w.see("b", Level::Critical), None);
        w.see("a", Level::Ok);
        w.forget("a");
        assert_eq!(w.see("a", Level::Critical), None);
    }

    #[test]
    fn the_setting_decides_which_crossings_count() {
        for (alerts, low, critical) in [
            (Alerts::Off, None, None),
            (Alerts::Low, Some(Level::Low), Some(Level::Critical)),
            (Alerts::Critical, None, Some(Level::Critical)),
        ] {
            let mut w = Watch::new(alerts);
            w.see("a", Level::Ok);
            assert_eq!(w.see("a", Level::Low), low);
            assert_eq!(w.see("a", Level::Critical), critical);
        }
        assert_eq!(Alerts::default(), Alerts::Off);
    }
}
