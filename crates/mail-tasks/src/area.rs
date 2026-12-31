//! Private and business, and which of the two is shown. On every platform, for
//! the mail needs the choice where there is no Wabe.

/// What a space of the Wabe is for. An account's area (private, business) is
/// mapped to one of these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Purpose {
    Private,
    Business,
}

/// Which areas are shown, in the mail and in the tasks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AreaFilter {
    #[default]
    All,
    Private,
    Business,
}

impl AreaFilter {
    pub fn shows(self, purpose: Purpose) -> bool {
        match self {
            Self::All => true,
            Self::Private => purpose == Purpose::Private,
            Self::Business => purpose == Purpose::Business,
        }
    }
}
