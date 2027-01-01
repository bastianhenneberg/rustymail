//! Sets up the Wabe that comes with the package, or lifts an older one.
//!
//! The Wabe's own `install.sh` does it, without root, for this user alone. It
//! only goes upwards, and it places none beside one that came another way.
//! RustyMail asks `--check` first and touches nothing if the answer is
//! "current". The codes stand in `docs/install.md` of the Wabe.
//!
//! It happens only where the package has put the Wabe ([`bundle`]). A build
//! from `cargo` has none, so no developer and no test ever runs the real
//! installer by accident.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where the package puts `wabe`, `wabe.sha256` and `install.sh`.
const BUNDLE: &str = "/usr/lib/rustymail/wabe";
/// How many seconds another program gets that is installing the Wabe right now.
const OTHER_RUN: &str = "60"; // i18n: keep — argument of the installer

/// What the installer said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// There, current or newer, and answering.
    Ready,
    Missing,
    Outdated,
    /// Installed, but its daemon does not answer.
    NotAnswering,
    /// No Linux, or no systemd for this user.
    NotHere,
    /// Belongs to the package manager; RustyMail leaves it alone.
    OfPackageManager,
    /// Another Wabe is in use here, from this path. RustyMail uses it and
    /// leaves it alone.
    Foreign(String),
    /// In the words of the installer. Empty if it had none.
    Failed(String),
}

/// How far the setting up is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SetUp {
    /// No Wabe came with this build.
    NoBundle,
    Running,
    /// `update`: an older one is there, so the button says "Aktualisieren".
    Over {
        outcome: Outcome,
        update: bool,
    },
}

/// The Wabe of the package, if there is one. A test build looks where
/// `RUSTYMAIL_WABE_BUNDLE` points, and only below the temporary directory.
pub(crate) fn bundle() -> Option<PathBuf> {
    let dir = if cfg!(any(test, feature = "test-support")) {
        test_bundle(std::env::var_os("RUSTYMAIL_WABE_BUNDLE").map(PathBuf::from))?
    } else {
        PathBuf::from(BUNDLE)
    };
    dir.join("install.sh").is_file().then_some(dir)
}

fn test_bundle(named: Option<PathBuf>) -> Option<PathBuf> {
    named.filter(|dir| mail_tasks::link::below_temp(&dir.join("install.sh")))
}

/// Checks, and installs or lifts if needed. Blocks until it is over.
pub(crate) fn set_up(bundle: &Path) -> SetUp {
    set_up_with(|check| run(bundle, check))
}

fn set_up_with(run: impl Fn(bool) -> Outcome) -> SetUp {
    let found = run(true);
    let update = found == Outcome::Outdated;
    // A check fails for instance after a run that was cut off (logged out while
    // it installed): the next run takes that one back first. It refuses to
    // replace a newer Wabe by itself, so asking it does no harm.
    let outcome = match found {
        Outcome::Missing | Outcome::Outdated | Outcome::Failed(_) => run(false),
        found => found,
    };
    SetUp::Over { outcome, update }
}

fn run(bundle: &Path, check: bool) -> Outcome {
    let mut command = Command::new(bundle.join("install.sh"));
    if check {
        command.arg("--check");
    }
    let result = command
        .arg("--from")
        .arg(bundle)
        .args(["--wait", OTHER_RUN]) // i18n: keep — argument of the installer
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match result {
        Ok(output) => {
            let outcome = outcome(
                output.status.code(),
                &String::from_utf8_lossy(&output.stdout),
            );
            tracing::info!(check, ?outcome, "installer of the Wabe");
            outcome
        }
        Err(error) => {
            tracing::warn!(%error, "installer of the Wabe did not start");
            Outcome::Failed(error.to_string())
        }
    }
}

/// The code decides; the JSON line only adds which of two things 12 means,
/// where another Wabe lies, and the sentence of a failure.
fn outcome(code: Option<i32>, stdout: &str) -> Outcome {
    #[derive(Default, serde::Deserialize)]
    #[serde(default)]
    struct Line {
        result: String,
        message: String,
        path: Option<String>,
        same_bytes: Option<bool>,
    }
    let line: Line = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
        .unwrap_or_default();
    if line.same_bytes == Some(false) {
        // Every copy of a version comes out of the same build script.
        tracing::warn!("the bundled Wabe is another build of the installed version");
    }
    match code {
        // 14: a newer one than ours, from another package. It can do all that
        // ours can.
        Some(0 | 10 | 11 | 14) => Outcome::Ready,
        Some(12) if line.result == "missing" => Outcome::Missing,
        Some(12) => Outcome::Outdated,
        Some(13) => Outcome::NotAnswering,
        Some(20) => Outcome::NotHere,
        Some(21) => Outcome::OfPackageManager,
        Some(22) => Outcome::Foreign(line.path.unwrap_or_default()),
        _ => Outcome::Failed(line.message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// The line of `docs/install.md` of 0.15.0.
    fn json(result: &str, code: i32) -> String {
        let path = if code == 22 { r#""/opt/wabe""# } else { "null" };
        format!(
            r#"{{"result":"{result}","code":{code},"version":"0.15.0","previous":null,"installed":null,"path":{path},"same_bytes":null,"message":"Satz"}}"#
        )
    }

    /// Plays an installer: one outcome per call, and which calls came.
    fn play(outcomes: &[Outcome]) -> (SetUp, Vec<bool>) {
        let left = RefCell::new(outcomes.to_vec());
        let calls = RefCell::new(Vec::new());
        let over = set_up_with(|check| {
            calls.borrow_mut().push(check);
            left.borrow_mut().remove(0)
        });
        (over, calls.into_inner())
    }

    fn over(outcome: Outcome, update: bool) -> SetUp {
        SetUp::Over { outcome, update }
    }

    #[test]
    fn every_code_of_the_installer_has_its_meaning() {
        for (code, result, expected) in [
            (0, "current", Outcome::Ready),
            (10, "installed", Outcome::Ready),
            (11, "upgraded", Outcome::Ready),
            (12, "missing", Outcome::Missing),
            (12, "outdated", Outcome::Outdated),
            (13, "no_answer", Outcome::NotAnswering),
            (14, "newer", Outcome::Ready),
            (15, "busy", Outcome::Failed("Satz".into())),
            (20, "not_here", Outcome::NotHere),
            (21, "package", Outcome::OfPackageManager),
            (22, "foreign", Outcome::Foreign("/opt/wabe".into())),
            (1, "failed", Outcome::Failed("Satz".into())),
        ] {
            assert_eq!(outcome(Some(code), &json(result, code)), expected, "{code}");
        }
    }

    #[test]
    fn an_installer_that_was_killed_or_says_nothing_has_failed() {
        assert_eq!(outcome(None, ""), Outcome::Failed(String::new()));
        assert_eq!(outcome(Some(77), "Hallo"), Outcome::Failed(String::new()));
    }

    #[test]
    fn a_current_wabe_is_only_looked_at() {
        let (end, calls) = play(&[Outcome::Ready]);
        assert_eq!(end, over(Outcome::Ready, false));
        assert_eq!(calls, [true], "never without --check");
    }

    #[test]
    fn what_came_another_way_and_a_silent_daemon_are_left_alone() {
        for found in [
            Outcome::OfPackageManager,
            Outcome::Foreign("/opt/wabe".into()),
            Outcome::NotAnswering,
            Outcome::NotHere,
        ] {
            let (end, calls) = play(std::slice::from_ref(&found));
            assert_eq!(end, over(found, false));
            assert_eq!(calls, [true]);
        }
    }

    #[test]
    fn a_missing_one_is_installed_and_an_old_one_lifted() {
        let (end, calls) = play(&[Outcome::Missing, Outcome::Ready]);
        assert_eq!(end, over(Outcome::Ready, false));
        assert_eq!(calls, [true, false]);
        let (end, _) = play(&[Outcome::Outdated, Outcome::Failed("x".into())]);
        assert_eq!(end, over(Outcome::Failed("x".into()), true));
    }

    #[test]
    fn a_run_that_was_cut_off_is_made_good() {
        let cut_off = Outcome::Failed("Ein Lauf wurde abgebrochen".into());
        let (end, calls) = play(&[cut_off, Outcome::Ready]);
        assert_eq!(end, over(Outcome::Ready, false));
        assert_eq!(calls, [true, false]);
    }

    #[test]
    fn a_test_build_never_takes_the_wabe_of_the_package() {
        assert_eq!(test_bundle(None), None);
        assert_eq!(test_bundle(Some(BUNDLE.into())), None);
        let temp = std::env::temp_dir();
        assert_eq!(test_bundle(Some(temp.clone())), Some(temp));
    }

    /// Through a real process, with a script that touches nothing.
    #[test]
    fn the_script_of_the_bundle_is_asked_with_check_first() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rustymail-bundle-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("install.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho \"$*\" >> \"$(dirname \"$0\")/calls\"\n\
             [ \"$1\" = --check ] && { echo '{\"result\":\"missing\"}'; exit 12; }\nexit 10\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(set_up(&dir), over(Outcome::Ready, false));
        let calls = std::fs::read_to_string(dir.join("calls")).unwrap();
        let from = dir.display();
        assert_eq!(
            calls,
            format!("--check --from {from} --wait 60\n--from {from} --wait 60\n")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
