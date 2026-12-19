use std::sync::Arc;

use super::*;
use crate::{Einrichtung, Ereignis, EreignisHoerer, Tresor};

struct Leer;
impl Tresor for Leer {
    fn lies(&self, _: String) -> Ergebnis<Option<String>> {
        Ok(None)
    }
    fn schreib(&self, _: String, _: String) -> Ergebnis<()> {
        Ok(())
    }
    fn loesche(&self, _: String) -> Ergebnis<()> {
        Ok(())
    }
}
impl EreignisHoerer for Leer {
    fn hoere(&self, _: Ereignis) {}
}

fn postfach() -> (Arc<Kern>, tempfile::TempDir) {
    let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
    let kern = Kern::neu(
        Einrichtung {
            datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
        },
        Arc::new(Leer),
        Arc::new(Leer),
    )
    .expect("Kern");
    {
        let speicher = kern.speicher().expect("Speicher");
        for befehl in [
            "INSERT INTO konten (id, beschriftung, adresse, protokoll)
             VALUES ('k1', 'Ich', 'ich@beispiel.de', 'imap')",
            "INSERT INTO ordner (id, konto_id, pfad) VALUES ('k1/INBOX', 'k1', 'INBOX')",
        ] {
            speicher.verbindung().execute(befehl, []).expect(befehl);
        }
    }
    (kern, verzeichnis)
}

/// Legt eine Mail mit diesen Kopfzeilen ab, wie der Abgleich es täte.
fn mail(kern: &Kern, id: &str, koepfe: &str) -> String {
    let mut speicher = kern.speicher().expect("Speicher");
    let id = format!("k1/INBOX/{id}");
    speicher
        .nachrichten_schreiben(&[mail_store::Nachrichtenzeile {
            id: id.clone(),
            konto_id: "k1".into(),
            ordner_id: "k1/INBOX".into(),
            server_kennung: id.clone(),
            message_id: None,
            thread_schluessel: id.clone(),
            betreff: "Angebote".into(),
            betreff_normalisiert: "angebote".into(),
            von_name: None,
            von_adresse: "shop@beispiel.de".into(),
            gesendet_am: 1,
            groesse: 1,
            flaggen: String::new(),
            gelesen: true,
            markiert: false,
            hat_anhang: false,
            empfaenger: None,
        }])
        .expect("Nachricht");
    let roh = format!("{koepfe}Subject: Angebote\r\n\r\n<img src=\"https://x.example/p.gif\">\r\n");
    speicher
        .koerper_schreiben(&id, None, None, roh.as_bytes())
        .expect("Körper");
    id
}

async fn stand(kern: &Kern, id: &str) -> Bilderfreigabe {
    let stand = kern.bilderstand(vec![id.to_owned()]).await;
    stand.expect("Stand").remove(0).freigabe
}

const VON: &str = "From: Shop <shop@beispiel.de>\r\n";
const ECHT: &str =
    "Authentication-Results: mx.ich.de; dkim=pass header.d=beispiel.de; dmarc=pass\r\n";
const FALSCH: &str =
    "Authentication-Results: mx.ich.de; dkim=fail header.d=beispiel.de; dmarc=fail\r\n";

#[tokio::test]
async fn freigabe_setzen_und_entfernen() {
    let (kern, _ordner) = postfach();
    let id = mail(&kern, "1", &format!("{ECHT}{VON}"));
    assert_eq!(stand(&kern, &id).await, Bilderfreigabe::Keine);

    let setzen = || kern.bilderfreigabe_setzen("shop@beispiel.de".into());
    setzen().await.expect("setzen");
    setzen().await.expect("zweimal ist einmal");
    assert_eq!(stand(&kern, &id).await, Bilderfreigabe::Sofort);
    assert_eq!(
        kern.bilderfreigaben().await.expect("Liste"),
        ["shop@beispiel.de"]
    );

    kern.bilderfreigabe_entfernen("shop@beispiel.de".into())
        .await
        .expect("entfernen");
    assert_eq!(stand(&kern, &id).await, Bilderfreigabe::Keine);
    assert!(kern.bilderfreigaben().await.expect("Liste").is_empty());
}

#[tokio::test]
async fn gross_und_kleinschreibung_ist_derselbe_absender() {
    let (kern, _ordner) = postfach();
    let id = mail(&kern, "1", "From: Shop <SHOP@Beispiel.de>\r\n");
    kern.bilderfreigabe_setzen(" Shop@BEISPIEL.de ".into())
        .await
        .expect("setzen");
    let stand = kern.bilderstand(vec![id]).await.expect("Stand").remove(0);
    assert_eq!(stand.absender, "shop@beispiel.de");
    assert_eq!(stand.freigabe, Bilderfreigabe::Sofort);
    kern.bilderfreigabe_entfernen("SHOP@beispiel.de".into())
        .await
        .expect("entfernen");
    assert!(kern.bilderfreigaben().await.expect("Liste").is_empty());
}

/// Je Adresse, nicht je Domain.
#[tokio::test]
async fn ein_anderer_absender_derselben_domain_ist_nicht_mitgemeint() {
    let (kern, _ordner) = postfach();
    let id = mail(&kern, "1", &format!("{ECHT}From: fremd@beispiel.de\r\n"));
    kern.bilderfreigabe_setzen("shop@beispiel.de".into())
        .await
        .expect("setzen");
    assert_eq!(stand(&kern, &id).await, Bilderfreigabe::Keine);
}

/// Dieselbe Adresse im „Von", aber der Empfangsserver hat die Fälschung
/// erkannt: Die Freigabe gilt für sie nicht.
#[tokio::test]
async fn eine_faelschung_laedt_trotz_freigabe_nicht() {
    let (kern, _ordner) = postfach();
    let echt = mail(&kern, "1", &format!("{ECHT}{VON}"));
    let falsch = mail(&kern, "2", &format!("{FALSCH}{VON}"));
    kern.bilderfreigabe_setzen("shop@beispiel.de".into())
        .await
        .expect("setzen");
    assert_eq!(stand(&kern, &echt).await, Bilderfreigabe::Sofort);
    assert_eq!(stand(&kern, &falsch).await, Bilderfreigabe::NichtBestaetigt);
}

/// Server setzen ihren Kopf obenauf. Was darunter steht, stand schon in der
/// Mail, als sie ankam — der Fälscher hat es selbst geschrieben.
#[tokio::test]
async fn nur_der_oberste_kopf_zaehlt() {
    let (kern, _ordner) = postfach();
    kern.bilderfreigabe_setzen("shop@beispiel.de".into())
        .await
        .expect("setzen");
    let mitgebracht = mail(&kern, "1", &format!("{FALSCH}{ECHT}{VON}"));
    assert_eq!(
        stand(&kern, &mitgebracht).await,
        Bilderfreigabe::NichtBestaetigt
    );
    // Umgekehrt: Ein früherer Server war unzufrieden, der eigene nicht.
    let weitergeleitet = mail(&kern, "2", &format!("{ECHT}{FALSCH}{VON}"));
    assert_eq!(stand(&kern, &weitergeleitet).await, Bilderfreigabe::Sofort);
}

#[tokio::test]
async fn ohne_den_kopf_gilt_die_adresse_allein() {
    let (kern, _ordner) = postfach();
    let id = mail(&kern, "1", VON);
    kern.bilderfreigabe_setzen("shop@beispiel.de".into())
        .await
        .expect("setzen");
    assert_eq!(stand(&kern, &id).await, Bilderfreigabe::Sofort);
}

/// Zwei Absender in einem „Von" oder zwei „Von": Geprüft ist höchstens einer.
#[tokio::test]
async fn ohne_eindeutigen_absender_gibt_es_nichts_freizugeben() {
    let (kern, _ordner) = postfach();
    kern.bilderfreigabe_setzen("shop@beispiel.de".into())
        .await
        .expect("setzen");
    for (id, von) in [
        ("1", "From: shop@beispiel.de, boese@x.example\r\n"),
        ("2", "From: boese@x.example\r\nFrom: shop@beispiel.de\r\n"),
        ("3", ""),
    ] {
        let id = mail(&kern, id, von);
        let stand = kern.bilderstand(vec![id]).await.expect("Stand").remove(0);
        assert_eq!(stand.absender, "", "{von}");
        assert_eq!(stand.freigabe, Bilderfreigabe::Keine, "{von}");
    }
    let stand = kern.bilderstand(vec!["gibt es nicht".into()]).await;
    assert_eq!(stand.expect("Stand")[0].freigabe, Bilderfreigabe::Keine);
}

#[tokio::test]
async fn freigegeben_wird_nur_eine_adresse() {
    let (kern, _ordner) = postfach();
    for keine in ["", "  ", "beispiel.de", "@beispiel.de", "shop@"] {
        let ergebnis = kern.bilderfreigabe_setzen(keine.into()).await;
        assert!(matches!(ergebnis, Err(Fehler::Eingabe { .. })), "{keine:?}");
    }
}

/// Wie die Köpfe wirklich aussehen: Stalwart, Gmail, Microsoft 365.
#[test]
fn echte_schreibweisen_werden_gelesen() {
    for kopf in [
        " mail.ich.de;\r\n\tdkim=pass header.d=beispiel.de header.s=202609e header.b=Ab/c=;\r\n\
         \tspf=pass (mail.ich.de: domain of a@b.de) smtp.mailfrom=a@b.de;\r\n\
         \tdmarc=pass header.from=beispiel.de policy.dmarc=none\r\n",
        " mx.google.com; dkim=pass header.i=@beispiel.de header.s=s1 header.b=\"x/y=\";\r\n spf=none",
        // Microsoft nennt keinen Server, die erste Prüfung steht ganz vorn.
        " dkim=pass (signature was verified) header.d=beispiel.de;dmarc=bestguesspass",
        " spf=fail smtp.mailfrom=b.de; dkim=none; dmarc=pass action=none header.from=beispiel.de",
        " mx 1; DKIM/1 = Pass (gut (sehr)) Header.D = Beispiel.DE",
        // Zwei Signaturen, eine davon unterwegs zerbrochen.
        " mx; dkim=fail header.d=versand.example; dkim=pass header.d=beispiel.de",
    ] {
        assert!(bestaetigt(kopf, "beispiel.de"), "{kopf}");
    }
    assert!(bestaetigt(
        "mx; dkim=pass header.d=beispiel.de",
        "news.beispiel.de"
    ));
}

#[test]
fn was_nicht_fuer_die_domain_spricht_bestaetigt_nichts() {
    for kopf in [
        "",
        "mx; none",
        "mx; dkim=none; dmarc=none",
        "mx; dkim=pass",
        "mx; spf=pass smtp.mailfrom=beispiel.de",
        // Gültig unterschrieben, aber von jemand anderem.
        "mx; dkim=pass header.d=boese.example; dmarc=none",
        "mx; dkim=pass header.d=boesesbeispiel.de",
        "mx; dkim=pass header.d=fremd.beispiel.de",
        "mx; dkim=pass header.d=de",
        "mx; dmarc=pass header.from=boese.example",
        "mx; dkim=pass header.d=beispiel.de; dmarc=fail header.from=beispiel.de",
        // Vom Absender bestimmter Text in Kommentar und Anführungszeichen.
        "mx; spf=fail (helo x; dkim=pass header.d=beispiel.de) smtp.helo=x",
        "mx; spf=fail (a \\) ; dkim=pass header.d=beispiel.de) smtp.helo=x",
        "mx; spf=fail smtp.mailfrom=\"a; dkim=pass header.d=beispiel.de; b\"@x.example",
        "mx; dkim=fail reason=\"x header.d=beispiel.de\" header.d=beispiel.de",
        "mx; dkim=fail header.b=ab= dkim=pass header.d=beispiel.de",
    ] {
        assert!(!bestaetigt(kopf, "beispiel.de"), "{kopf}");
    }
}
