//! What the Wabe at the other end understands.
//!
//! The Wabe refuses a field or a request it does not know. So nothing is sent
//! that its hello does not announce (`docs/protocol.md`, "New in 0.13.0" and
//! "New in 0.14.0"). The version number is never asked: a feature can come in
//! any version.

/// Read from `features` in the hello of the Wabe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// `records`: tasks and lists at all (0.12.0).
    pub tasks: bool,
    /// `records_2`: rename and order lists (0.13.0).
    pub edit_lists: bool,
    /// `records_3`: status, priority, urgency and its switch (0.14.0).
    pub details: bool,
}

impl Capabilities {
    pub fn from_features<S: AsRef<str>>(features: &[S]) -> Self {
        let has = |name: &str| features.iter().any(|feature| feature.as_ref() == name);
        let tasks = has("records");
        Self {
            tasks,
            // Without `records` the other two mean nothing.
            edit_lists: tasks && has("records_2"),
            details: tasks && has("records_3"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(features: &[&str]) -> (bool, bool, bool) {
        let can = Capabilities::from_features(features);
        (can.tasks, can.edit_lists, can.details)
    }

    #[test]
    fn each_version_can_what_its_hello_says() {
        assert_eq!(of(&[]), (false, false, false), "up to 0.9");
        assert_eq!(of(&["connection"]), (false, false, false), "0.11");
        assert_eq!(of(&["connection", "records"]), (true, false, false), "0.12");
        assert_eq!(
            of(&["connection", "records", "records_2"]),
            (true, true, false),
            "0.13"
        );
        assert_eq!(
            of(&["connection", "records", "records_2", "records_3"]),
            (true, true, true),
            "0.14"
        );
    }

    #[test]
    fn an_unknown_feature_changes_nothing() {
        assert_eq!(of(&["records", "records_99"]), (true, false, false));
    }

    #[test]
    fn details_without_tasks_count_for_nothing() {
        assert_eq!(of(&["records_2", "records_3"]), (false, false, false));
    }
}
