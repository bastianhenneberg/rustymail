//! `ClaudeAbo` gegen eine Attrappe: ein kleines Shell-Skript, das statt
//! `claude` aufgerufen wird. Es schreibt seine Schalter, seine Umgebung,
//! seinen Arbeitsordner und was über stdin kam in einen Ordner des Tests
//! und gibt eine feste Antwort. Kein echtes `claude` nötig.

#![cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]

mod support;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mail_ai::{
    AssistantError, ClaudeSubscription, FIXED_ENV, LoginStatus, PASSED_THROUGH, Source,
    SubscriptionCli, check_login, search_program, search_program_in,
};
use mail_assistant::Action;

/// Erkennbarer Text in der Mail: Er darf nur über stdin ankommen.
const MAIL_MARKER: &str = "MAILTEXT-7c1e-nur-stdin";

/// Ein eigener Ordner je Test, unter dem temporären Ordner.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let target_path =
            std::env::temp_dir().join(format!("rustymail-abo-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&target_path).expect("Testordner");
        Self(target_path)
    }

    fn target_path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn read_file(&self, name: &str) -> String {
        std::fs::read_to_string(self.target_path(name)).unwrap_or_default()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Schreibt die Attrappe. `antwort` ist Shell-Code, der nach dem
/// Mitschreiben läuft (Ausgabe, Ende).
fn fake(folder: &Folder, reply: &str) -> PathBuf {
    let logging = folder.0.display();
    let script = format!(
        r#"#!/bin/sh
for a in "$@"; do printf '%s\n' "$a"; done > {logging}/argv
env > {logging}/env
pwd > {logging}/pwd
cat > {logging}/stdin
{reply}
"#
    );
    let target_path = folder.target_path("claude");
    std::fs::write(&target_path, script).expect("Attrappe");
    std::fs::set_permissions(&target_path, std::fs::Permissions::from_mode(0o755)).expect("Rechte");
    target_path
}

fn json_response(text: &str) -> String {
    format!("cat <<'ENDE'\n{text}\nENDE")
}

const GOOD_RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"","structured_output":{"zusammenfassung":"Herr Beispiel fragt nach dem Angebot."}}"#;

fn source(folder: &Folder, claude: PathBuf, model: Option<&str>) -> ClaudeSubscription {
    ClaudeSubscription::new(
        claude,
        model.map(str::to_owned),
        folder.target_path("arbeit"),
    )
}

fn mail() -> mail_assistant::MailContent {
    support::test_mail(&format!("Hallo, {MAIL_MARKER}. Wann kommt das Angebot?"))
}

#[tokio::test]
async fn summary_via_fake() {
    let folder = Folder::new();
    let claude = fake(&folder, &json_response(GOOD_RESULT));
    let suggestion = source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .expect("Vorschlag");
    assert_eq!(
        suggestion.summary.as_deref(),
        Some("Herr Beispiel fragt nach dem Angebot.")
    );
}

/// Die Schalter, die die Werkzeuge abschalten, stehen alle da; keiner, der
/// sie wieder einschaltet.
#[tokio::test]
async fn flags_without_tools() {
    let folder = Folder::new();
    let claude = fake(&folder, &json_response(GOOD_RESULT));
    source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .expect("Vorschlag");
    let argv: Vec<String> = folder
        .read_file("argv")
        .lines()
        .map(str::to_owned)
        .collect();
    let after = |flags: &str| {
        argv.iter()
            .position(|a| a == flags)
            .and_then(|i| argv.get(i + 1))
            .cloned()
    };
    assert_eq!(argv[0], "-p");
    assert_eq!(after("--tools").as_deref(), Some(""), "{argv:?}");
    for flags in [
        "--strict-mcp-config",
        "--safe-mode",
        "--disable-slash-commands",
        "--no-session-persistence",
    ] {
        assert!(argv.iter().any(|a| a == flags), "{flags} fehlt");
    }
    assert_eq!(after("--permission-mode").as_deref(), Some("dontAsk"));
    assert_eq!(after("--permission-prompts").as_deref(), Some("none"));
    assert_eq!(after("--output-format").as_deref(), Some("json"));
    assert!(after("--json-schema").is_some_and(|s| s.contains("zusammenfassung")));
    for forbidden in [
        "--dangerously-skip-permissions",
        "--allow-dangerously-skip-permissions",
        "--mcp-config",
        "--add-dir",
        "--allowedTools",
        "--allowed-tools",
        "--settings",
        "--plugin-dir",
        "--agents",
        "--model",
    ] {
        assert!(!argv.iter().any(|a| a == forbidden), "{forbidden} steht da");
    }
}

/// Der Mailtext kommt nur über stdin, nie in der Kommandozeile.
#[tokio::test]
async fn mail_text_only_via_stdin() {
    let folder = Folder::new();
    let claude = fake(&folder, &json_response(GOOD_RESULT));
    source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .expect("Vorschlag");
    assert!(folder.read_file("stdin").contains(MAIL_MARKER));
    assert!(!folder.read_file("argv").contains(MAIL_MARKER));
    assert!(!folder.read_file("env").contains(MAIL_MARKER));
}

/// Nur die durchgelassenen Namen kommen an, dazu `PATH` (und was die Shell
/// selbst setzt).
#[tokio::test]
async fn environment_is_cleared() {
    let folder = Folder::new();
    let claude = fake(&folder, &json_response(GOOD_RESULT));
    source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .expect("Vorschlag");
    let from_the_shell = ["PWD", "SHLVL", "_", "OLDPWD"];
    for line in folder.read_file("env").lines() {
        let name = line.split('=').next().unwrap_or_default();
        assert!(
            name == "PATH"
                || PASSED_THROUGH.contains(&name)
                || FIXED_ENV.iter().any(|(fixed, _)| *fixed == name)
                || from_the_shell.contains(&name),
            "{name} kam durch"
        );
    }
    // Keine eigenen Wiederholungen, kein Ersatzmodell.
    let env = folder.read_file("env");
    assert!(env.contains("CLAUDE_CODE_MAX_RETRIES=0\n"), "{env}");
    assert!(env.contains("CLAUDE_CODE_NO_MODEL_FALLBACK=1\n"), "{env}");
    for key in ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "CARGO_PKG_NAME"] {
        assert!(!folder.read_file("env").contains(key), "{key}");
    }
}

/// Arbeitsordner ist der eigene, leere Ordner — er wird angelegt.
#[tokio::test]
async fn working_dir_is_its_own() {
    let folder = Folder::new();
    let claude = fake(&folder, &json_response(GOOD_RESULT));
    source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .expect("Vorschlag");
    let pwd = folder.read_file("pwd");
    assert_eq!(
        Path::new(pwd.trim()).canonicalize().unwrap(),
        folder.target_path("arbeit").canonicalize().unwrap()
    );
}

/// Liegt etwas im Arbeitsordner, läuft nichts.
#[tokio::test]
async fn nonempty_working_dir_does_not_run() {
    let folder = Folder::new();
    let claude = fake(&folder, &json_response(GOOD_RESULT));
    std::fs::create_dir_all(folder.target_path("arbeit")).unwrap();
    std::fs::write(folder.target_path("arbeit/CLAUDE.md"), "fremd").unwrap();
    let error = source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .unwrap_err();
    assert!(matches!(error, AssistantError::Setup { .. }), "{error:?}");
    assert!(!folder.target_path("argv").exists(), "die Attrappe lief");
}

#[tokio::test]
async fn custom_model_is_passed() {
    let folder = Folder::new();
    let claude = fake(&folder, &json_response(GOOD_RESULT));
    source(&folder, claude, Some("opus"))
        .run(&Action::Summarize, &mail())
        .await
        .expect("Vorschlag");
    let argv = folder.read_file("argv");
    assert!(argv.contains("--model\nopus\n"), "{argv}");
}

/// Eine Antwort außerhalb der Form ist ein Fehler, kein halber Vorschlag.
#[tokio::test]
async fn invalid_response_is_error() {
    let folder = Folder::new();
    let claude = fake(
        &folder,
        &json_response(
            r#"{"type":"result","subtype":"success","is_error":false,"structured_output":{"zusammenfassung":""}}"#,
        ),
    );
    let error = source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .unwrap_err();
    assert!(
        matches!(error, AssistantError::Unusable { .. }),
        "{error:?}"
    );

    let claude = fake(&folder, "echo 'kein json'");
    let error = source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .unwrap_err();
    assert!(
        matches!(error, AssistantError::ProgramFailed { .. }),
        "{error:?}"
    );
}

#[tokio::test]
async fn not_logged_in() {
    let folder = Folder::new();
    let claude = fake(
        &folder,
        &format!(
            "{}\nexit 1",
            json_response(
                r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#
            )
        ),
    );
    let error = source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "claude ist nicht angemeldet – bitte im Terminal `claude` starten und anmelden."
    );
}

#[tokio::test]
async fn subscription_limit() {
    let folder = Folder::new();
    let claude = fake(
        &folder,
        &format!(
            "{}\nexit 1",
            json_response(
                r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"Claude AI usage limit reached"}"#
            )
        ),
    );
    let error = source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .unwrap_err();
    assert_eq!(error, AssistantError::SubscriptionLimit);
}

/// Ein stderr, das die Mail zitiert, taucht in keinem Fehlertext auf.
#[tokio::test]
async fn stderr_never_in_error_text() {
    let folder = Folder::new();
    let claude = fake(
        &folder,
        &format!("echo 'Fehler bei {MAIL_MARKER}' >&2\nexit 3"),
    );
    let error = source(&folder, claude, None)
        .run(&Action::Summarize, &mail())
        .await
        .unwrap_err();
    assert!(!error.to_string().contains(MAIL_MARKER));
    assert!(!format!("{error:?}").contains(MAIL_MARKER));
}

/// Zeitgrenze: Der Fehler kommt rechtzeitig, und auch ein Kind des
/// Programms ist danach beendet (die ganze Prozessgruppe).
#[tokio::test]
async fn timeout_kills_the_group() {
    let folder = Folder::new();
    let child_pid = folder.target_path("kindpid");
    let claude = fake(
        &folder,
        &format!("sleep 300 &\necho $! > {}\nwait", child_pid.display()),
    );
    let started_at = Instant::now();
    let error = source(&folder, claude, None)
        .with_time_limit(Duration::from_secs(1))
        .run(&Action::Summarize, &mail())
        .await
        .unwrap_err();
    assert_eq!(error, AssistantError::Timeout { seconds: 1 });
    assert!(started_at.elapsed() < Duration::from_secs(10));
    let pid = std::fs::read_to_string(&child_pid).expect("Kind lief");
    let pid = pid.trim();
    // Kurz warten, bis das Signal angekommen ist.
    let mut alive = true;
    for _ in 0..50 {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        // Weg, oder ein Zombie ohne Elternteil, der gleich abgeräumt wird.
        if stat.is_empty() || stat.split_whitespace().nth(2) == Some("Z") {
            alive = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!alive, "Kind {pid} lebt noch");
}

/// Abbruch: Wird der Auftrag verworfen (die Oberfläche lässt ihn fallen),
/// stirbt die Gruppe ebenso.
#[tokio::test]
async fn cancel_kills_the_group() {
    let folder = Folder::new();
    let child_pid = folder.target_path("kindpid");
    let claude = fake(
        &folder,
        &format!("sleep 300 &\necho $! > {}\nwait", child_pid.display()),
    );
    let source = source(&folder, claude, None);
    let mail = mail();
    let action = source.run(&Action::Summarize, &mail);
    let _ = tokio::time::timeout(Duration::from_millis(800), action).await;
    let pid = std::fs::read_to_string(&child_pid).expect("Kind lief");
    let pid = pid.trim();
    let mut alive = true;
    for _ in 0..50 {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        if stat.is_empty() || stat.split_whitespace().nth(2) == Some("Z") {
            alive = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!alive, "Kind {pid} lebt noch");
}

#[tokio::test]
async fn not_found() {
    let folder = Folder::new();
    let error = source(&folder, folder.target_path("gibtsnicht"), None)
        .run(&Action::Summarize, &mail())
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "claude nicht gefunden.");
}

#[test]
fn search_custom_path_path_and_usual_locations() {
    let folder = Folder::new();
    let claude = fake(&folder, "");
    let own = claude.to_str().unwrap();

    // Eigener Pfad gilt allein.
    assert_eq!(
        search_program(SubscriptionCli::Claude, Some(own), None, None),
        Some(claude.clone())
    );
    assert_eq!(
        search_program(
            SubscriptionCli::Claude,
            Some("/gibt/es/nicht/claude"),
            Some(folder.0.clone().into()),
            None
        ),
        None
    );
    // Über PATH. Ohne feste Orte: `/usr/bin/claude` des Rechners soll den
    // Test nicht entscheiden.
    assert_eq!(
        search_program_in(
            SubscriptionCli::Claude,
            None,
            &[],
            Some(folder.0.clone().into()),
        ),
        Some(claude.clone())
    );
    // Über ~/.local/bin, ohne PATH. Die festen Orte im Heimordner, ohne die
    // des Systems (aus demselben Grund).
    let home = Folder::new();
    std::fs::create_dir_all(home.target_path(".local/bin")).unwrap();
    std::fs::copy(&claude, home.target_path(".local/bin/claude")).unwrap();
    let in_home = home_locations(&home);
    assert_eq!(
        search_program_in(SubscriptionCli::Claude, None, &in_home, Some("".into())),
        Some(home.target_path(".local/bin/claude"))
    );
    // Eine Datei ohne Ausführrecht zählt nicht.
    std::fs::set_permissions(
        home.target_path(".local/bin/claude"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let found = search_program_in(SubscriptionCli::Claude, None, &in_home, Some("".into()));
    assert_ne!(found, Some(home.target_path(".local/bin/claude")));
}

/// Die festen Orte für `home`, ohne die des Systems (`/usr/bin`,
/// `/usr/local/bin`): Was dort auf dem Testrechner liegt, soll keinen Test
/// entscheiden.
fn home_locations(home: &Folder) -> Vec<PathBuf> {
    SubscriptionCli::Claude
        .fixed_locations(Some(&home.0))
        .into_iter()
        .filter(|location| location.starts_with(&home.0))
        .collect()
}

/// Legt ein ausführbares Skript an.
fn script(file: &Path, contents: &str) {
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, contents).unwrap();
    std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Das Startskript des Kontenwechslers, wie es auf laptop und desktop im
/// PATH der laufenden App vorn liegt (gemessen 22.12.2026).
const LAUNCHER: &str = "#!/bin/bash\nexec omarchy-agent-account-exec claude \"$@\"\n";

#[test]
fn fixed_locations_in_required_order() {
    let home = PathBuf::from("/home/jemand");
    assert_eq!(
        SubscriptionCli::Claude.fixed_locations(Some(&home)),
        [
            PathBuf::from("/usr/bin"),
            PathBuf::from("/usr/local/bin"),
            home.join(".local/bin"),
            home.join(".claude/local"),
            home.join(".npm-global/bin"),
        ]
    );
}

/// Der gemessene Fall: Der Wechsler steht im PATH vorn, ein echtes
/// `claude` liegt an einem festen Ort. Gefunden wird das echte.
#[test]
fn search_finds_real_claude_before_launcher_in_path() {
    let launcher = Folder::new();
    script(&launcher.target_path("claude"), LAUNCHER);
    let home = Folder::new();
    let real = home.target_path(".local/bin/claude");
    script(&real, "#!/bin/sh\nexec /opt/claude-code/claude \"$@\"\n");

    let path = std::env::join_paths([launcher.0.clone(), PathBuf::from("/usr/bin")]).unwrap();
    assert_eq!(
        search_program_in(
            SubscriptionCli::Claude,
            None,
            &home_locations(&home),
            Some(path)
        ),
        Some(real)
    );
}

/// Ohne `claude` an einem festen Ort: Der Wechsler im PATH wird
/// übersprungen, ein späterer Treffer im PATH gilt. Ist der Wechsler der
/// einzige, ist `claude` nicht gefunden.
#[test]
fn search_skips_launcher_in_path() {
    let launcher = Folder::new();
    script(&launcher.target_path("claude"), LAUNCHER);
    let later = Folder::new();
    script(
        &later.target_path("claude"),
        "#!/bin/sh\nexec node /usr/lib/node_modules/@anthropic-ai/claude-code/cli.js \"$@\"\n",
    );
    let path = std::env::join_paths([launcher.0.clone(), later.0.clone()]).unwrap();
    assert_eq!(
        search_program_in(SubscriptionCli::Claude, None, &[], Some(path)),
        Some(later.target_path("claude"))
    );
    assert_eq!(
        search_program_in(
            SubscriptionCli::Claude,
            None,
            &[],
            Some(launcher.0.clone().into())
        ),
        None
    );
    // Der eigene Pfad gilt allein, auch wenn er auf den Wechsler zeigt: Das
    // hat ein Mensch so eingetragen.
    let own = launcher.target_path("claude");
    assert_eq!(
        search_program_in(SubscriptionCli::Claude, own.to_str(), &[], None),
        Some(own)
    );
}

/// Das Startskript eines Pakets (wie `/usr/bin/claude` von claude-code)
/// geht weiter, am festen Ort wie im PATH.
#[test]
fn search_accepts_package_launcher_script() {
    let package = Folder::new();
    script(
        &package.target_path("claude"),
        "#!/bin/sh\nexport DISABLE_AUTOUPDATER=1\nexec /usr/lib/claude-code/claude \"$@\"\n",
    );
    assert_eq!(
        search_program_in(
            SubscriptionCli::Claude,
            None,
            std::slice::from_ref(&package.0),
            None
        ),
        Some(package.target_path("claude"))
    );
    assert_eq!(
        search_program_in(
            SubscriptionCli::Claude,
            None,
            &[],
            Some(package.0.clone().into())
        ),
        Some(package.target_path("claude"))
    );
}

#[tokio::test]
async fn login_from_auth_status() {
    let folder = Folder::new();
    let claude = fake(
        &folder,
        r#"if [ "$1 $2" = "auth status" ]; then echo '{"loggedIn":true,"subscriptionType":"max"}'; fi"#,
    );
    assert_eq!(
        check_login(SubscriptionCli::Claude, &claude).await,
        LoginStatus::LoggedIn {
            subscription: Some("max".into())
        }
    );
    let claude = fake(&folder, r#"echo '{"loggedIn":false}'; exit 1"#);
    assert_eq!(
        check_login(SubscriptionCli::Claude, &claude).await,
        LoginStatus::NotLoggedIn
    );
    let claude = fake(&folder, "echo was anderes");
    assert_eq!(
        check_login(SubscriptionCli::Claude, &claude).await,
        LoginStatus::Unknown
    );
}
