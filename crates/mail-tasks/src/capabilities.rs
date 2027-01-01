//! What the Wabe at the other end understands.
//!
//! The Wabe refuses a field or a request it does not know. So nothing is sent
//! that its hello does not announce (`docs/protocol.md`, "New in 0.13.0" and
//! later). The version number is never asked: a feature can come in any
//! version.

/// Read from `features` in the hello of the Wabe.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    /// `records`: tasks and lists at all (0.12.0).
    pub tasks: bool,
    /// `records_2`: rename and order lists (0.13.0).
    pub edit_lists: bool,
    /// `records_3`: status, priority, urgency and its switch (0.14.0).
    pub details: bool,
    /// `spaces_2`: the business space, a place next to another task or list,
    /// and the base list (0.15.0).
    pub spaces: bool,
}

impl Capabilities {
    pub fn from_features<S: AsRef<str>>(features: &[S]) -> Self {
        let has = |name: &str| features.iter().any(|feature| feature.as_ref() == name);
        let tasks = has("records");
        Self {
            tasks,
            // Without `records` the others mean nothing.
            edit_lists: tasks && has("records_2"),
            details: tasks && has("records_3"),
            spaces: tasks && has("spaces_2"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(features: &[&str]) -> [bool; 4] {
        let can = Capabilities::from_features(features);
        [can.tasks, can.edit_lists, can.details, can.spaces]
    }

    #[test]
    fn each_version_can_what_its_hello_says() {
        let features = [
            "connection",
            "records",
            "records_2",
            "records_3",
            "spaces_2",
        ];
        assert_eq!(of(&[]), [false; 4], "up to 0.9");
        for (known, version, expected) in [
            (1, "0.11", [false, false, false, false]),
            (2, "0.12", [true, false, false, false]),
            (3, "0.13", [true, true, false, false]),
            (4, "0.14", [true, true, true, false]),
            (5, "0.15", [true, true, true, true]),
        ] {
            assert_eq!(of(&features[..known]), expected, "{version}");
        }
    }

    #[test]
    fn an_unknown_feature_changes_nothing() {
        assert_eq!(of(&["records", "records_99"]), [true, false, false, false]);
    }

    #[test]
    fn details_without_tasks_count_for_nothing() {
        assert_eq!(of(&["records_2", "records_3", "spaces_2"]), [false; 4]);
    }
}
