//! HTML-Signatur mit Logo, gegen einen echten Server (#11448): einsetzen →
//! als Entwurf ablegen → auf einem zweiten Gerät öffnen (Signatur nicht
//! doppelt) → senden → im Eingang liegt `multipart/mixed` mit
//! `alternative` + `related`, und die `cid:` im HTML passt zur Content-ID
//! des Logos.
//!
//! Benutzer `anhaenge` im GreenMail-Container (schreibt sich selbst). Die
//! Rohfassungen landen zusätzlich als .eml in `RUSTYMAIL_EML_ABLAGE`, falls
//! gesetzt — für den Gegentest in anderen Programmen.
//!
//! ```sh
//! RUSTYMAIL_EML_ABLAGE=/var/tmp/rm-signaturen-bilder \
//!   cargo test -p mail-core --test signatur_gegen_greenmail -- --ignored --nocapture
//! ```

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use mail_core::{
    Datei, Einrichtung, Entwurfsinhalt, Ereignis, EreignisHoerer, Ergebnis, Kern, Kontoentwurf,
    Ordnerrolle, Protokoll, Schreibart, Signaturart, Tresor, Verbindungsdaten, Verschluesselung,
};
use mail_proto::Kontobackend;

const BENUTZER: &str = "anhaenge";
const LOGO: &[u8] = include_bytes!("daten/signatur-logo.png");

/// So kommt eine Signatur aus einem Generator: Tabelle, Inline-Stile, ein
/// Verweis — und hier dazu, was die Bereinigung entfernen muss.
const SIGNATUR: &str = r#"<table cellpadding="0" cellspacing="0" style="font-family:Arial,sans-serif;font-size:13px;color:#333">
<tr><td style="padding-bottom:6px"><b style="font-size:15px;color:#16a085">Bastian Henneberg</b><br>Peppermint Digital</td></tr>
<tr><td>Tel. 0421 123 456 · <a href="https://peppermint-digital.de" style="color:#16a085">peppermint-digital.de</a></td></tr>
</table><script>alert('x')</script><img src="https://fremd.invalid/zaehler.gif" onerror="stehlen()" width="1" height="1">"#;

#[derive(Default)]
struct Taschentresor {
    inhalt: Mutex<HashMap<String, String>>,
}

impl Tresor for Taschentresor {
    fn lies(&self, kennung: String) -> Ergebnis<Option<String>> {
        Ok(self.inhalt.lock().unwrap().get(&kennung).cloned())
    }
    fn schreib(&self, kennung: String, geheimnis: String) -> Ergebnis<()> {
        self.inhalt.lock().unwrap().insert(kennung, geheimnis);
        Ok(())
    }
    fn loesche(&self, kennung: String) -> Ergebnis<()> {
        self.inhalt.lock().unwrap().remove(&kennung);
        Ok(())
    }
}

struct Taub;

impl EreignisHoerer for Taub {
    fn hoere(&self, _ereignis: Ereignis) {}
}

struct Geraet {
    kern: Arc<Kern>,
    konto_id: String,
    entwuerfe: String,
    _verzeichnis: tempfile::TempDir,
}

async fn geraet() -> Geraet {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Taschentresor::default()),
        Arc::new(Taub),
    )
    .expect("Kern");
    let konto_id = kern
        .konto_anlegen(Kontoentwurf {
            absendername: Some("Bastian Henneberg".into()),
            beschriftung: "Signatur".into(),
            adresse: format!("{BENUTZER}@localhost"),
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                host: "localhost".into(),
                port: 3993,
                benutzer: BENUTZER.into(),
                verschluesselung: Verschluesselung::Tls,
                anmeldeart: mail_core::Anmeldeart::Passwort,
                anbieter: None,
                jmap_sitzung: None,
                smtp_host: Some("localhost".into()),
                smtp_port: Some(3465),
            },
            geheimnis: "geheim".into(),
        })
        .await
        .expect("anlegen");
    let entwuerfe = kern
        .ordner(konto_id.clone())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|ordner| ordner.rolle == Ordnerrolle::Entwuerfe)
        .map(|ordner| ordner.id)
        .unwrap_or_else(|| format!("{konto_id}/Drafts"));
    Geraet {
        kern,
        konto_id,
        entwuerfe,
        _verzeichnis: verzeichnis,
    }
}

fn server() -> mail_proto::imap::ImapBackend {
    mail_proto::imap::ImapBackend::neu_ungeprueft(mail_proto::Zugang {
        host: "localhost".to_owned(),
        port: 3993,
        benutzer: BENUTZER.to_owned(),
        geheimnis: "geheim".to_owned(),
        verschluesselung: mail_proto::Verschluesselung::Tls,
        anmeldeart: mail_proto::Anmeldeart::Passwort,
        senden: None,
    })
}

async fn beim_server(pfad: &str, betreff: &str) -> Vec<Vec<u8>> {
    let server = server();
    let seite = server
        .kopfzeilen(pfad, None, u32::MAX)
        .await
        .expect("Bestand");
    let mut gefunden = Vec::new();
    for kopf in seite.kopfzeilen {
        if kopf.betreff == betreff {
            gefunden.push(
                server
                    .rohfassung(pfad, &kopf.kennung)
                    .await
                    .expect("Rohfassung"),
            );
        }
    }
    gefunden
}

fn ablegen(name: &str, roh: &[u8]) {
    if let Ok(ordner) = std::env::var("RUSTYMAIL_EML_ABLAGE") {
        std::fs::create_dir_all(&ordner).expect("Ablage");
        let pfad = std::path::Path::new(&ordner).join(name);
        std::fs::write(&pfad, roh).expect("schreiben");
        println!("abgelegt: {}", pfad.display());
    }
}

/// Prüft den Aufbau und gibt die Content-ID des Logos zurück.
fn aufbau_pruefen(roh: &[u8]) -> String {
    let quelle = String::from_utf8_lossy(roh);
    let stelle = |was: &str| {
        quelle
            .find(was)
            .unwrap_or_else(|| panic!("{was} fehlt:\n{quelle}"))
    };
    let reihenfolge = [
        stelle("Content-Type: multipart/mixed"),
        stelle("Content-Type: multipart/alternative"),
        stelle("Content-Type: text/plain"),
        stelle("Content-Type: multipart/related"),
        stelle("Content-Type: text/html"),
        stelle("Content-Type: image/png"),
        stelle("Content-Type: application/pdf"),
    ];
    assert!(
        reihenfolge.windows(2).all(|paar| paar[0] < paar[1]),
        "Aufbau: {reihenfolge:?}\n{quelle}"
    );

    let nachricht = mail_parser::MessageParser::default()
        .parse(roh)
        .expect("zerlegbar");
    let html = nachricht.body_html(0).expect("HTML");
    let text = nachricht.body_text(0).expect("Text");
    let logo = nachricht
        .attachments()
        .find(|teil| teil.content_id().is_some())
        .expect("Logo mit Content-ID");
    assert_eq!(logo.decoded().as_ref(), LOGO, "Logo byte-gleich");
    let cid = logo
        .content_id()
        .expect("cid")
        .trim_matches(['<', '>'])
        .to_owned();
    assert!(
        html.contains(&format!("cid:{cid}")),
        "cid passt nicht: {html}"
    );
    // Auf schmalen Bildschirmen nicht breiter als die Mail (#11448).
    assert!(
        html.contains("max-width:100%;height:auto"),
        "Logo ohne max-width: {html}"
    );
    for weg in ["<script", "alert(", "onerror", "fremd.invalid"] {
        assert!(!html.contains(weg), "{weg} im HTML: {html}");
    }
    assert!(html.contains("Bastian Henneberg") && html.contains("Guten Tag,"));
    assert!(
        html.find("Guten Tag,").expect("Text") < html.find("Bastian Henneberg").expect("Sig"),
        "Signatur unter dem Text"
    );
    assert!(
        text.contains("-- ") && text.contains("Bastian Henneberg"),
        "{text}"
    );
    assert!(!text.contains('<'), "Textteil ohne Marken: {text}");
    let pdf = nachricht
        .attachments()
        .find(|teil| teil.attachment_name() == Some("angebot.pdf"))
        .expect("PDF");
    assert!(!pdf.is_inline());
    cid
}

#[tokio::test]
#[ignore = "braucht den GreenMail-Container mit Benutzer `anhaenge`"]
async fn html_signatur_mit_logo_geht_als_entwurf_und_als_mail() {
    let rechner = geraet().await;
    let jetzt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("Uhr")
        .as_nanos();
    let betreff = format!("Signatur mit Logo {jetzt}");

    let signatur = rechner
        .kern
        .html_signatur_setzen(rechner.konto_id.clone(), SIGNATUR.into())
        .await
        .expect("HTML");
    assert_eq!(signatur.art, Signaturart::Html);
    assert_eq!(signatur.fremde_bilder, 1, "der Zähler ist fremd");
    println!("Hinweise: {:?}", signatur.hinweise);
    let signatur = rechner
        .kern
        .signatur_bild_einfuegen(
            rechner.konto_id.clone(),
            Datei {
                dateiname: "peppermint-logo.png".into(),
                medientyp: None,
                inhalt: LOGO.to_vec(),
            },
        )
        .await
        .expect("Logo");
    // Den Zähler entfernt die Person, indem sie das HTML ohne ihn einsetzt —
    // „Bilder übernehmen" würde ihn holen, und den gibt es nicht.
    let mit_zaehler = signatur.html.clone().expect("HTML");
    let anfang = mit_zaehler
        .find(r#"<img src="https://fremd.invalid"#)
        .expect("Zähler");
    let ende = anfang + mit_zaehler[anfang..].find('>').expect("Ende") + 1;
    let ohne_zaehler = format!("{}{}", &mit_zaehler[..anfang], &mit_zaehler[ende..]);
    let signatur = rechner
        .kern
        .html_signatur_setzen(rechner.konto_id.clone(), ohne_zaehler)
        .await
        .expect("HTML ohne Zähler");
    assert_eq!(signatur.fremde_bilder, 0, "{:?}", signatur.html);
    assert_eq!(signatur.bilder.len(), 1, "das Logo bleibt");
    let uebernommen = rechner
        .kern
        .signatur_bilder_uebernehmen(rechner.konto_id.clone())
        .await
        .expect("nichts zu holen");
    assert_eq!(uebernommen.bilder.len(), 1);

    let vorlage = rechner
        .kern
        .schreibvorlage(rechner.konto_id.clone(), Schreibart::Neu, None)
        .await
        .expect("Vorlage");
    assert!(vorlage.html_signatur);
    let inhalt = Entwurfsinhalt {
        konto_id: rechner.konto_id.clone(),
        art: Schreibart::Neu,
        bezug_nachricht_id: None,
        an: format!("{BENUTZER}@localhost"),
        kopie: String::new(),
        blindkopie: String::new(),
        betreff: betreff.clone(),
        text: "Guten Tag,\n\nanbei das Angebot. Bei Fragen melden Sie sich gern.".into(),
        mit_signatur: true,
        dokument: None,
    };
    let id = vorlage.entwurf_id.clone();
    rechner
        .kern
        .entwurf_speichern(id.clone(), 1, inhalt.clone())
        .await
        .expect("speichern");
    rechner
        .kern
        .entwurf_anhaengen(
            id.clone(),
            vec![Datei {
                dateiname: "angebot.pdf".into(),
                medientyp: None,
                inhalt: b"%PDF-1.4\n% Angebot\n".to_vec(),
            }],
        )
        .await
        .expect("anhängen");
    rechner
        .kern
        .entwuerfe_abgleichen(rechner.konto_id.clone())
        .await
        .expect("ablegen");

    // Der Entwurf beim Server hat dieselbe Form wie die Mail.
    let entwuerfe_pfad = rechner
        .entwuerfe
        .split_once('/')
        .map(|(_, pfad)| pfad.to_owned())
        .expect("Pfad");
    let entwurf = beim_server(&entwuerfe_pfad, &betreff).await;
    assert_eq!(entwurf.len(), 1);
    aufbau_pruefen(&entwurf[0]);
    ablegen("signatur-entwurf.eml", &entwurf[0]);

    // Ein zweites Gerät öffnet ihn: Text ohne Signatur, Signatur an, das
    // Logo kein Anhang.
    let telefon = geraet().await;
    telefon
        .kern
        .abgleichen(telefon.entwuerfe.clone())
        .await
        .expect("Abgleich");
    let zeile = telefon
        .kern
        .entwuerfe(telefon.entwuerfe.clone())
        .await
        .expect("Liste")
        .into_iter()
        .find(|zeile| zeile.betreff == betreff)
        .expect("Entwurf auf dem Telefon");
    let offen = telefon
        .kern
        .entwurf_oeffnen(telefon.entwuerfe.clone(), zeile.thread_id)
        .await
        .expect("öffnen");
    assert_eq!(offen.inhalt.text.trim_end(), inhalt.text);
    assert!(offen.inhalt.mit_signatur);
    assert!(!offen.verliert_formatierung);
    assert_eq!(
        offen
            .anhaenge
            .iter()
            .map(|a| a.dateiname.as_str())
            .collect::<Vec<_>>(),
        ["angebot.pdf"]
    );
    telefon
        .kern
        .entwurf_verwerfen(offen.id)
        .await
        .expect("Telefon verwirft seine Kopie");

    rechner.kern.entwurf_senden(id).await.expect("senden");
    let mut angekommen = Vec::new();
    for _ in 0..40 {
        angekommen = beim_server("INBOX", &betreff).await;
        if !angekommen.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(angekommen.len(), 1);
    let cid = aufbau_pruefen(&angekommen[0]);
    println!(
        "angekommen, Logo unter cid:{cid}, {} Bytes",
        angekommen[0].len()
    );
    ablegen("signatur-mail.eml", &angekommen[0]);

    // Die Schnellantwort (`antworten`, ohne Entwurf) trägt die Signatur
    // auch, mit dem Logo als Inline-Bild.
    let eingang = rechner
        .kern
        .ordner(rechner.konto_id.clone())
        .await
        .expect("Ordner")
        .into_iter()
        .find(|ordner| ordner.rolle == Ordnerrolle::Eingang)
        .expect("Eingang")
        .id;
    rechner
        .kern
        .abgleichen(eingang.clone())
        .await
        .expect("abgleichen");
    let gespraech = rechner
        .kern
        .threads(eingang.clone(), None, 50)
        .await
        .expect("Gespräche")
        .zeilen
        .into_iter()
        .find(|zeile| zeile.betreff == betreff)
        .expect("das Gespräch");
    rechner
        .kern
        .antworten(
            eingang,
            gespraech.thread_id,
            "Danke, ist angekommen.".into(),
        )
        .await
        .expect("antworten");
    let antwort_betreff = format!("Re: {betreff}");
    let mut antwort = Vec::new();
    for _ in 0..40 {
        antwort = beim_server("INBOX", &antwort_betreff).await;
        if !antwort.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
    }
    assert_eq!(antwort.len(), 1, "die Antwort");
    let quelle = String::from_utf8_lossy(&antwort[0]);
    assert!(quelle.contains("multipart/related"), "{quelle}");
    let nachricht = mail_parser::MessageParser::default()
        .parse(&antwort[0])
        .expect("zerlegbar");
    let html = nachricht.body_html(0).expect("HTML");
    let eigen = html.find("Danke, ist angekommen.").expect("eigener Text");
    let unterschrift = html.find("Bastian Henneberg").expect("Signatur");
    // `antworten` schickt den Text, wie er kommt — ohne Zitat.
    assert!(eigen < unterschrift, "{html}");
    assert_eq!(html.matches("data-rustymail-signatur").count(), 1, "{html}");
    let logo = nachricht
        .attachments()
        .find(|teil| teil.content_id().is_some())
        .expect("Logo");
    assert_eq!(logo.decoded().as_ref(), LOGO);
    ablegen("signatur-schnellantwort.eml", &antwort[0]);
}
