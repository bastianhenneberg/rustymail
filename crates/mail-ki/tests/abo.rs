//! `ClaudeAbo` gegen eine Attrappe: ein kleines Shell-Skript, das statt
//! `claude` aufgerufen wird. Es schreibt seine Schalter, seine Umgebung,
//! seinen Arbeitsordner und was über stdin kam in einen Ordner des Tests
//! und gibt eine feste Antwort. Kein echtes `claude` nötig.

#![cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]

mod hilfe;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mail_assistent::Auftrag;
use mail_ki::{
    Aboprogramm, Anmeldestand, Assistentfehler, ClaudeAbo, DURCHGELASSEN, FESTE_UMGEBUNG, Quelle,
    anmeldung_pruefen, programm_suchen, programm_suchen_in,
};

/// Erkennbarer Text in der Mail: Er darf nur über stdin ankommen.
const MAILMARKE: &str = "MAILTEXT-7c1e-nur-stdin";

/// Ein eigener Ordner je Test, unter dem temporären Ordner.
struct Ordner(PathBuf);

impl Ordner {
    fn neu() -> Self {
        let pfad =
            std::env::temp_dir().join(format!("rustymail-abo-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&pfad).expect("Testordner");
        Self(pfad)
    }

    fn pfad(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn lies(&self, name: &str) -> String {
        std::fs::read_to_string(self.pfad(name)).unwrap_or_default()
    }
}

impl Drop for Ordner {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Schreibt die Attrappe. `antwort` ist Shell-Code, der nach dem
/// Mitschreiben läuft (Ausgabe, Ende).
fn attrappe(ordner: &Ordner, antwort: &str) -> PathBuf {
    let protokoll = ordner.0.display();
    let skript = format!(
        r#"#!/bin/sh
for a in "$@"; do printf '%s\n' "$a"; done > {protokoll}/argv
env > {protokoll}/env
pwd > {protokoll}/pwd
cat > {protokoll}/stdin
{antwort}
"#
    );
    let pfad = ordner.pfad("claude");
    std::fs::write(&pfad, skript).expect("Attrappe");
    std::fs::set_permissions(&pfad, std::fs::Permissions::from_mode(0o755)).expect("Rechte");
    pfad
}

fn json_antwort(text: &str) -> String {
    format!("cat <<'ENDE'\n{text}\nENDE")
}

const GUT: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"","structured_output":{"zusammenfassung":"Herr Beispiel fragt nach dem Angebot."}}"#;

fn quelle(ordner: &Ordner, claude: PathBuf, modell: Option<&str>) -> ClaudeAbo {
    ClaudeAbo::neu(claude, modell.map(str::to_owned), ordner.pfad("arbeit"))
}

fn mail() -> mail_assistent::Mailinhalt {
    hilfe::testmail(&format!("Hallo, {MAILMARKE}. Wann kommt das Angebot?"))
}

#[tokio::test]
async fn zusammenfassung_ueber_die_attrappe() {
    let ordner = Ordner::neu();
    let claude = attrappe(&ordner, &json_antwort(GUT));
    let vorschlag = quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .expect("Vorschlag");
    assert_eq!(
        vorschlag.zusammenfassung.as_deref(),
        Some("Herr Beispiel fragt nach dem Angebot.")
    );
}

/// Die Schalter, die die Werkzeuge abschalten, stehen alle da; keiner, der
/// sie wieder einschaltet.
#[tokio::test]
async fn schalter_ohne_werkzeuge() {
    let ordner = Ordner::neu();
    let claude = attrappe(&ordner, &json_antwort(GUT));
    quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .expect("Vorschlag");
    let argv: Vec<String> = ordner.lies("argv").lines().map(str::to_owned).collect();
    let nach = |schalter: &str| {
        argv.iter()
            .position(|a| a == schalter)
            .and_then(|i| argv.get(i + 1))
            .cloned()
    };
    assert_eq!(argv[0], "-p");
    assert_eq!(nach("--tools").as_deref(), Some(""), "{argv:?}");
    for schalter in [
        "--strict-mcp-config",
        "--safe-mode",
        "--disable-slash-commands",
        "--no-session-persistence",
    ] {
        assert!(argv.iter().any(|a| a == schalter), "{schalter} fehlt");
    }
    assert_eq!(nach("--permission-mode").as_deref(), Some("dontAsk"));
    assert_eq!(nach("--permission-prompts").as_deref(), Some("none"));
    assert_eq!(nach("--output-format").as_deref(), Some("json"));
    assert!(nach("--json-schema").is_some_and(|s| s.contains("zusammenfassung")));
    for verboten in [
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
        assert!(!argv.iter().any(|a| a == verboten), "{verboten} steht da");
    }
}

/// Der Mailtext kommt nur über stdin, nie in der Kommandozeile.
#[tokio::test]
async fn mailtext_nur_ueber_stdin() {
    let ordner = Ordner::neu();
    let claude = attrappe(&ordner, &json_antwort(GUT));
    quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .expect("Vorschlag");
    assert!(ordner.lies("stdin").contains(MAILMARKE));
    assert!(!ordner.lies("argv").contains(MAILMARKE));
    assert!(!ordner.lies("env").contains(MAILMARKE));
}

/// Nur die durchgelassenen Namen kommen an, dazu `PATH` (und was die Shell
/// selbst setzt).
#[tokio::test]
async fn umgebung_ist_geleert() {
    let ordner = Ordner::neu();
    let claude = attrappe(&ordner, &json_antwort(GUT));
    quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .expect("Vorschlag");
    let von_der_shell = ["PWD", "SHLVL", "_", "OLDPWD"];
    for zeile in ordner.lies("env").lines() {
        let name = zeile.split('=').next().unwrap_or_default();
        assert!(
            name == "PATH"
                || DURCHGELASSEN.contains(&name)
                || FESTE_UMGEBUNG.iter().any(|(fest, _)| *fest == name)
                || von_der_shell.contains(&name),
            "{name} kam durch"
        );
    }
    // Keine eigenen Wiederholungen, kein Ersatzmodell.
    let env = ordner.lies("env");
    assert!(env.contains("CLAUDE_CODE_MAX_RETRIES=0\n"), "{env}");
    assert!(env.contains("CLAUDE_CODE_NO_MODEL_FALLBACK=1\n"), "{env}");
    for schluessel in ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "CARGO_PKG_NAME"] {
        assert!(!ordner.lies("env").contains(schluessel), "{schluessel}");
    }
}

/// Arbeitsordner ist der eigene, leere Ordner — er wird angelegt.
#[tokio::test]
async fn arbeitsordner_ist_der_eigene() {
    let ordner = Ordner::neu();
    let claude = attrappe(&ordner, &json_antwort(GUT));
    quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .expect("Vorschlag");
    let pwd = ordner.lies("pwd");
    assert_eq!(
        Path::new(pwd.trim()).canonicalize().unwrap(),
        ordner.pfad("arbeit").canonicalize().unwrap()
    );
}

/// Liegt etwas im Arbeitsordner, läuft nichts.
#[tokio::test]
async fn arbeitsordner_nicht_leer_laeuft_nicht() {
    let ordner = Ordner::neu();
    let claude = attrappe(&ordner, &json_antwort(GUT));
    std::fs::create_dir_all(ordner.pfad("arbeit")).unwrap();
    std::fs::write(ordner.pfad("arbeit/CLAUDE.md"), "fremd").unwrap();
    let fehler = quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .unwrap_err();
    assert!(
        matches!(fehler, Assistentfehler::Einrichtung { .. }),
        "{fehler:?}"
    );
    assert!(!ordner.pfad("argv").exists(), "die Attrappe lief");
}

#[tokio::test]
async fn eigenes_modell_geht_mit() {
    let ordner = Ordner::neu();
    let claude = attrappe(&ordner, &json_antwort(GUT));
    quelle(&ordner, claude, Some("opus"))
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .expect("Vorschlag");
    let argv = ordner.lies("argv");
    assert!(argv.contains("--model\nopus\n"), "{argv}");
}

/// Eine Antwort außerhalb der Form ist ein Fehler, kein halber Vorschlag.
#[tokio::test]
async fn ungueltige_antwort_ist_fehler() {
    let ordner = Ordner::neu();
    let claude = attrappe(
        &ordner,
        &json_antwort(
            r#"{"type":"result","subtype":"success","is_error":false,"structured_output":{"zusammenfassung":""}}"#,
        ),
    );
    let fehler = quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .unwrap_err();
    assert!(
        matches!(fehler, Assistentfehler::Unbrauchbar { .. }),
        "{fehler:?}"
    );

    let claude = attrappe(&ordner, "echo 'kein json'");
    let fehler = quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .unwrap_err();
    assert!(
        matches!(fehler, Assistentfehler::ProgrammFehler { .. }),
        "{fehler:?}"
    );
}

#[tokio::test]
async fn nicht_angemeldet() {
    let ordner = Ordner::neu();
    let claude = attrappe(
        &ordner,
        &format!(
            "{}\nexit 1",
            json_antwort(
                r#"{"type":"result","subtype":"success","is_error":true,"result":"Not logged in · Please run /login"}"#
            )
        ),
    );
    let fehler = quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .unwrap_err();
    assert_eq!(
        fehler.to_string(),
        "claude ist nicht angemeldet – bitte im Terminal `claude` starten und anmelden."
    );
}

#[tokio::test]
async fn abo_grenze() {
    let ordner = Ordner::neu();
    let claude = attrappe(
        &ordner,
        &format!(
            "{}\nexit 1",
            json_antwort(
                r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"Claude AI usage limit reached"}"#
            )
        ),
    );
    let fehler = quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .unwrap_err();
    assert_eq!(fehler, Assistentfehler::AboGrenze);
}

/// Ein stderr, das die Mail zitiert, taucht in keinem Fehlertext auf.
#[tokio::test]
async fn stderr_nie_im_fehlertext() {
    let ordner = Ordner::neu();
    let claude = attrappe(
        &ordner,
        &format!("echo 'Fehler bei {MAILMARKE}' >&2\nexit 3"),
    );
    let fehler = quelle(&ordner, claude, None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .unwrap_err();
    assert!(!fehler.to_string().contains(MAILMARKE));
    assert!(!format!("{fehler:?}").contains(MAILMARKE));
}

/// Zeitgrenze: Der Fehler kommt rechtzeitig, und auch ein Kind des
/// Programms ist danach beendet (die ganze Prozessgruppe).
#[tokio::test]
async fn zeitgrenze_beendet_die_gruppe() {
    let ordner = Ordner::neu();
    let kindpid = ordner.pfad("kindpid");
    let claude = attrappe(
        &ordner,
        &format!("sleep 300 &\necho $! > {}\nwait", kindpid.display()),
    );
    let beginn = Instant::now();
    let fehler = quelle(&ordner, claude, None)
        .mit_frist(Duration::from_secs(1))
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .unwrap_err();
    assert_eq!(fehler, Assistentfehler::Zeitueberschreitung { sekunden: 1 });
    assert!(beginn.elapsed() < Duration::from_secs(10));
    let pid = std::fs::read_to_string(&kindpid).expect("Kind lief");
    let pid = pid.trim();
    // Kurz warten, bis das Signal angekommen ist.
    let mut lebt = true;
    for _ in 0..50 {
        let stand = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        // Weg, oder ein Zombie ohne Elternteil, der gleich abgeräumt wird.
        if stand.is_empty() || stand.split_whitespace().nth(2) == Some("Z") {
            lebt = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!lebt, "Kind {pid} lebt noch");
}

/// Abbruch: Wird der Auftrag verworfen (die Oberfläche lässt ihn fallen),
/// stirbt die Gruppe ebenso.
#[tokio::test]
async fn abbruch_beendet_die_gruppe() {
    let ordner = Ordner::neu();
    let kindpid = ordner.pfad("kindpid");
    let claude = attrappe(
        &ordner,
        &format!("sleep 300 &\necho $! > {}\nwait", kindpid.display()),
    );
    let quelle = quelle(&ordner, claude, None);
    let mail = mail();
    let auftrag = quelle.bearbeiten(&Auftrag::Zusammenfassen, &mail);
    let _ = tokio::time::timeout(Duration::from_millis(800), auftrag).await;
    let pid = std::fs::read_to_string(&kindpid).expect("Kind lief");
    let pid = pid.trim();
    let mut lebt = true;
    for _ in 0..50 {
        let stand = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
        if stand.is_empty() || stand.split_whitespace().nth(2) == Some("Z") {
            lebt = false;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(!lebt, "Kind {pid} lebt noch");
}

#[tokio::test]
async fn nicht_gefunden() {
    let ordner = Ordner::neu();
    let fehler = quelle(&ordner, ordner.pfad("gibtsnicht"), None)
        .bearbeiten(&Auftrag::Zusammenfassen, &mail())
        .await
        .unwrap_err();
    assert_eq!(fehler.to_string(), "claude nicht gefunden.");
}

#[test]
fn suchen_eigener_pfad_path_und_uebliche_orte() {
    let ordner = Ordner::neu();
    let claude = attrappe(&ordner, "");
    let eigen = claude.to_str().unwrap();

    // Eigener Pfad gilt allein.
    assert_eq!(
        programm_suchen(Aboprogramm::Claude, Some(eigen), None, None),
        Some(claude.clone())
    );
    assert_eq!(
        programm_suchen(
            Aboprogramm::Claude,
            Some("/gibt/es/nicht/claude"),
            Some(ordner.0.clone().into()),
            None
        ),
        None
    );
    // Über PATH. Ohne feste Orte: `/usr/bin/claude` des Rechners soll den
    // Test nicht entscheiden.
    assert_eq!(
        programm_suchen_in(
            Aboprogramm::Claude,
            None,
            &[],
            Some(ordner.0.clone().into()),
        ),
        Some(claude.clone())
    );
    // Über ~/.local/bin, ohne PATH. Die festen Orte im Heimordner, ohne die
    // des Systems (aus demselben Grund).
    let home = Ordner::neu();
    std::fs::create_dir_all(home.pfad(".local/bin")).unwrap();
    std::fs::copy(&claude, home.pfad(".local/bin/claude")).unwrap();
    let im_heim = heimorte(&home);
    assert_eq!(
        programm_suchen_in(Aboprogramm::Claude, None, &im_heim, Some("".into())),
        Some(home.pfad(".local/bin/claude"))
    );
    // Eine Datei ohne Ausführrecht zählt nicht.
    std::fs::set_permissions(
        home.pfad(".local/bin/claude"),
        std::fs::Permissions::from_mode(0o644),
    )
    .unwrap();
    let gefunden = programm_suchen_in(Aboprogramm::Claude, None, &im_heim, Some("".into()));
    assert_ne!(gefunden, Some(home.pfad(".local/bin/claude")));
}

/// Die festen Orte für `home`, ohne die des Systems (`/usr/bin`,
/// `/usr/local/bin`): Was dort auf dem Testrechner liegt, soll keinen Test
/// entscheiden.
fn heimorte(home: &Ordner) -> Vec<PathBuf> {
    Aboprogramm::Claude
        .feste_orte(Some(&home.0))
        .into_iter()
        .filter(|ort| ort.starts_with(&home.0))
        .collect()
}

/// Legt ein ausführbares Skript an.
fn skript(datei: &Path, inhalt: &str) {
    std::fs::create_dir_all(datei.parent().unwrap()).unwrap();
    std::fs::write(datei, inhalt).unwrap();
    std::fs::set_permissions(datei, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Das Startskript des Kontenwechslers, wie es auf laptop und desktop im
/// PATH der laufenden App vorn liegt (gemessen 22.12.2026).
const WECHSLER: &str = "#!/bin/bash\nexec omarchy-agent-account-exec claude \"$@\"\n";

#[test]
fn feste_orte_in_auftragsreihenfolge() {
    let home = PathBuf::from("/home/jemand");
    assert_eq!(
        Aboprogramm::Claude.feste_orte(Some(&home)),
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
fn suchen_echtes_claude_vor_dem_wechsler_im_path() {
    let wechsler = Ordner::neu();
    skript(&wechsler.pfad("claude"), WECHSLER);
    let home = Ordner::neu();
    let echt = home.pfad(".local/bin/claude");
    skript(&echt, "#!/bin/sh\nexec /opt/claude-code/claude \"$@\"\n");

    let path = std::env::join_paths([wechsler.0.clone(), PathBuf::from("/usr/bin")]).unwrap();
    assert_eq!(
        programm_suchen_in(Aboprogramm::Claude, None, &heimorte(&home), Some(path)),
        Some(echt)
    );
}

/// Ohne `claude` an einem festen Ort: Der Wechsler im PATH wird
/// übersprungen, ein späterer Treffer im PATH gilt. Ist der Wechsler der
/// einzige, ist `claude` nicht gefunden.
#[test]
fn suchen_ueberspringt_wechsler_im_path() {
    let wechsler = Ordner::neu();
    skript(&wechsler.pfad("claude"), WECHSLER);
    let danach = Ordner::neu();
    skript(
        &danach.pfad("claude"),
        "#!/bin/sh\nexec node /usr/lib/node_modules/@anthropic-ai/claude-code/cli.js \"$@\"\n",
    );
    let path = std::env::join_paths([wechsler.0.clone(), danach.0.clone()]).unwrap();
    assert_eq!(
        programm_suchen_in(Aboprogramm::Claude, None, &[], Some(path)),
        Some(danach.pfad("claude"))
    );
    assert_eq!(
        programm_suchen_in(
            Aboprogramm::Claude,
            None,
            &[],
            Some(wechsler.0.clone().into())
        ),
        None
    );
    // Der eigene Pfad gilt allein, auch wenn er auf den Wechsler zeigt: Das
    // hat ein Mensch so eingetragen.
    let eigen = wechsler.pfad("claude");
    assert_eq!(
        programm_suchen_in(Aboprogramm::Claude, eigen.to_str(), &[], None),
        Some(eigen)
    );
}

/// Das Startskript eines Pakets (wie `/usr/bin/claude` von claude-code)
/// geht weiter, am festen Ort wie im PATH.
#[test]
fn suchen_paket_startskript_geht() {
    let paket = Ordner::neu();
    skript(
        &paket.pfad("claude"),
        "#!/bin/sh\nexport DISABLE_AUTOUPDATER=1\nexec /usr/lib/claude-code/claude \"$@\"\n",
    );
    assert_eq!(
        programm_suchen_in(
            Aboprogramm::Claude,
            None,
            std::slice::from_ref(&paket.0),
            None
        ),
        Some(paket.pfad("claude"))
    );
    assert_eq!(
        programm_suchen_in(Aboprogramm::Claude, None, &[], Some(paket.0.clone().into())),
        Some(paket.pfad("claude"))
    );
}

#[tokio::test]
async fn anmeldung_aus_auth_status() {
    let ordner = Ordner::neu();
    let claude = attrappe(
        &ordner,
        r#"if [ "$1 $2" = "auth status" ]; then echo '{"loggedIn":true,"subscriptionType":"max"}'; fi"#,
    );
    assert_eq!(
        anmeldung_pruefen(Aboprogramm::Claude, &claude).await,
        Anmeldestand::Angemeldet {
            abo: Some("max".into())
        }
    );
    let claude = attrappe(&ordner, r#"echo '{"loggedIn":false}'; exit 1"#);
    assert_eq!(
        anmeldung_pruefen(Aboprogramm::Claude, &claude).await,
        Anmeldestand::NichtAngemeldet
    );
    let claude = attrappe(&ordner, "echo was anderes");
    assert_eq!(
        anmeldung_pruefen(Aboprogramm::Claude, &claude).await,
        Anmeldestand::Unbekannt
    );
}
