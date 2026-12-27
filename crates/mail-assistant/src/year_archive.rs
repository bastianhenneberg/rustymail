//! An archive sorted by year.
//!
//! Many mail programs file into "Archive / 2026". Such a folder says nothing
//! about what its mail is about, only when it is from. The model knows no
//! better than to choose by topic, and the kind of mail threw its choice
//! away: 28 of 75 right ones in a real account (26.12.2026, #12012). So the
//! model only says "the archive", and the date of the mail says which year.

/// The archive and the folder in it that takes the mail.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct YearArchive {
    /// The archive itself: "Archive".
    pub top: String,
    /// "Archive / 2026"; without a folder for that year the archive itself.
    pub folder: String,
    /// The account has archives only, no folder for any topic. Then the kind
    /// of mail has no topic to protect. With other folders it has: there a
    /// parcel notice is not to be suggested for the archive (136 instead of
    /// 159 of 160 right without this).
    pub only_archives: bool,
}

impl YearArchive {
    /// The first of `archives` that has folders named after years among
    /// `folder`. `year`: of the mail, by the same clock that files it.
    pub fn find(archives: &[String], folder: &[String], year: i64) -> Option<Self> {
        let year = year.to_string();
        archives.iter().find_map(|top| {
            let mut years = folder
                .iter()
                .filter(|path| year_in(top, path).is_some())
                .peekable();
            years.peek()?;
            let archived = |path: &String| {
                archives
                    .iter()
                    .any(|top| path == top || year_in(top, path).is_some())
            };
            Some(Self {
                top: top.clone(),
                folder: years
                    .find(|path| year_in(top, path) == Some(&year))
                    .unwrap_or(top)
                    .clone(),
                only_archives: folder.iter().all(archived),
            })
        })
    }

    /// Whether `path` is this archive or one of its years. A folder in it
    /// with another name is one like any other.
    pub(crate) fn contains(&self, path: &str) -> bool {
        path == self.top || year_in(&self.top, path).is_some()
    }
}

/// The year, if `path` is a folder named after one right below `top`.
fn year_in<'a>(top: &str, path: &'a str) -> Option<&'a str> {
    let name = path.strip_prefix(top)?.strip_prefix(" / ")?;
    is_year_name(name).then_some(name)
}

/// Whether a folder of this name in an archive holds the mail of one year.
pub fn is_year_name(name: &str) -> bool {
    name.len() == 4
        && (name.starts_with("19") || name.starts_with("20"))
        && name.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    const YEAR: i64 = 2026;

    fn find(archives: &[&str], folder: &[&str]) -> Option<(String, String)> {
        let owned = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        YearArchive::find(&owned(archives), &owned(folder), YEAR)
            .map(|archive| (archive.top, archive.folder))
    }

    #[test]
    fn the_date_of_the_mail_says_which_year() {
        let folder = ["Ablage", "Ablage / 2025", "Ablage / 2026", "Kunden"];
        assert_eq!(
            find(&["Ablage"], &folder),
            Some(("Ablage".into(), "Ablage / 2026".into()))
        );
        // No folder for that year yet: the archive itself.
        assert_eq!(
            find(&["Ablage"], &folder[..2]),
            Some(("Ablage".into(), "Ablage".into()))
        );
    }

    #[test]
    fn a_folder_with_another_name_is_a_topic() {
        for (folder, only) in [
            (&["Ablage", "Ablage / 2026", "Leer"][..], true),
            (&["Ablage", "Ablage / 2026", "Kunden"], false),
            (&["Ablage", "Ablage / 2026", "Ablage / Kunden"], false),
        ] {
            let folder: Vec<String> = folder.iter().map(|name| (*name).to_owned()).collect();
            let archive = YearArchive::find(&["Ablage".into(), "Leer".into()], &folder, YEAR);
            assert_eq!(archive.expect("one").only_archives, only, "{folder:?}");
        }
    }

    #[test]
    fn only_an_archive_with_years_right_below_it() {
        for folder in [
            "Ablage",
            "Ablage / Kunden",
            "Ablage / Alt / 2026",
            "Ablage / 2600",
        ] {
            assert_eq!(find(&["Ablage"], &[folder]), None, "{folder}");
        }
        // Years below another folder: its name is a topic.
        assert_eq!(find(&["Ablage"], &["Ablage", "Rechnungen / 2026"]), None);
        // The first one with years, not the first one.
        assert_eq!(
            find(&["Leer", "Ablage"], &["Leer", "Ablage", "Ablage / 2026"]),
            Some(("Ablage".into(), "Ablage / 2026".into()))
        );
    }
}
