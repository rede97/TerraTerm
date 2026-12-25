//! Display hints from the application, never authoritative process status.
use crate::i18n::tr;
use reconsole::{Activity, ActivityKind};
use std::fmt;

pub const IDLE: Activity = Activity {
    kind: ActivityKind::Idle,
    value: 0,
};

pub fn alert(current: Activity, previous: Activity, initial: bool) -> bool {
    use ActivityKind::*;
    !initial
        && current.kind != previous.kind
        && matches!(current.kind, Error | Success | Failure | Finished)
}

pub struct Label(pub Activity);

impl fmt::Display for Label {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ActivityKind::*;
        match self.0.kind {
            Idle => Ok(()),
            Progress => write!(f, "[{}%]  ", self.0.value),
            Error => write!(f, "[{} {}%]  ", tr("error"), self.0.value),
            Busy => f.write_str(tr("[running]  ")),
            Paused => write!(f, "[{} {}%]  ", tr("paused"), self.0.value),
            Success => f.write_str(tr("[done]  ")),
            Failure => f.write_str(tr("[failed]  ")),
            Finished => f.write_str(tr("[finished]  ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_and_repeated_error_percentages_do_not_flash() {
        use ActivityKind::*;
        let error = Activity {
            kind: Error,
            value: 17,
        };
        assert!(!alert(error, IDLE, true));
        assert!(alert(error, IDLE, false));
        let next = Activity {
            kind: Error,
            value: 40,
        };
        assert!(!alert(next, error, false));
        let full = Activity {
            kind: Progress,
            value: 100,
        };
        assert!(!alert(full, IDLE, false));
        let done = Activity {
            kind: Success,
            value: 0,
        };
        assert!(alert(done, full, false));
        assert!(!alert(done, full, true));
    }
}
