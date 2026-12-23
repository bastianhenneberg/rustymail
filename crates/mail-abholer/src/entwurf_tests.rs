use super::*;
use crate::testpostfach::{Stoerung, Testpostfach};

const ID: &str = "nanohive-a1@rustymail";
const ROH: &[u8] =
    b"From: ich@beispiel.de\r\nMessage-ID: <nanohive-a1@rustymail>\r\n\r\nAntwort\r\n";

async fn einmal(post: &Testpostfach) -> Ergebnis<Antwortablage> {
    let entwurf = Entwurf {
        message_id: ID.into(),
        roh: ROH.into(),
        am: 1_797_000_000_000,
    };
    ablegen_in(post, "Drafts", &entwurf).await
}

#[tokio::test]
async fn ein_zweiter_aufruf_legt_nichts_zweites_ab() {
    // Auch wenn die Suche des Servers nachhinkt.
    for suche_blind in [false, true] {
        let mut post = Testpostfach::neu();
        post.suche_blind = suche_blind;
        for _ in 0..2 {
            assert_eq!(einmal(&post).await.unwrap(), Antwortablage::Abgelegt);
        }
        assert_eq!(post.abgelegt(), 1, "blind: {suche_blind}");
    }
}

#[tokio::test]
async fn ohne_sicheres_nein_wird_nicht_ein_zweites_mal_abgelegt() {
    // Wie Stalwart bei einem vollen Ordner: Die Suche sagt nichts, und die
    // Antwort liegt hinter den neuesten Entwürfen.
    let mut post = Testpostfach::neu();
    post.suche_blind = true;
    assert_eq!(einmal(&post).await.unwrap(), Antwortablage::Abgelegt);
    for nummer in 0..NACHSEHEN_IN {
        let roh = format!("Message-ID: <anderer-{nummer}@rustymail>\r\n\r\nx\r\n");
        post.append("Drafts", roh.as_bytes(), 0, &[])
            .await
            .unwrap();
    }
    assert!(matches!(
        einmal(&post).await.unwrap(),
        Antwortablage::Unklar { .. }
    ));
    assert_eq!(post.abgelegt(), 1 + NACHSEHEN_IN as usize, "nichts doppelt");
}

#[tokio::test]
async fn gerissen_aber_angekommen_ist_abgelegt() {
    let post = Testpostfach::neu();
    post.stoeren(Stoerung::ReisstNachher);
    assert_eq!(einmal(&post).await.unwrap(), Antwortablage::Abgelegt);
    assert_eq!(post.abgelegt(), 1);
}

#[tokio::test]
async fn gerissen_und_nicht_zu_finden_ist_unklar_und_wird_nicht_wiederholt() {
    for stoerung in [Stoerung::ReisstVorher, Stoerung::BleibtWeg] {
        let post = Testpostfach::neu();
        post.stoeren(stoerung);
        assert!(matches!(
            einmal(&post).await.unwrap(),
            Antwortablage::Unklar { .. }
        ));
        assert_eq!(post.abgelegt(), 0, "kein zweiter Versuch");
    }
}

#[tokio::test]
async fn eine_abgelehnte_anmeldung_ist_ein_sicheres_nein() {
    let post = Testpostfach::neu();
    post.stoeren(Stoerung::Anmeldung);
    assert!(matches!(
        einmal(&post).await,
        Err(Fehler::AnmeldungAbgelehnt { .. })
    ));
}

#[test]
fn die_aktion_steht_in_der_message_id() {
    assert_eq!(message_id("a1").unwrap(), ID);
    for schlecht in ["", "a b", "a>\r\nBcc: x", "a@b", &"x".repeat(129)] {
        assert!(message_id(schlecht).is_err(), "{schlecht:?}");
    }
}

#[test]
fn fremde_kopfzeilen_schmuggeln_keine_eigenen_ein() {
    assert_eq!(einzeilig("Angebot\r\nBcc: x@y.de"), "Angebot  Bcc: x@y.de");
    assert_eq!(bezug_sauber("<m1@b.de>").as_deref(), Some("m1@b.de"));
    assert_eq!(bezug_sauber("m1@b.de>\r\nBcc: x@y.de"), None);
    assert_eq!(bezug_sauber(" "), None);
}

#[test]
fn ein_entwurf_nur_mit_brauchbarem_empfaenger_und_text() {
    let an = |adresse: &str| Address {
        name: Some("Eva\r\nBcc: x@y.de".into()),
        address: adresse.into(),
    };
    let (gut, boese) = ([an("eva@x.de")], [an("eva@x.de>\r\nBcc: x@y.de")]);
    let antwort = Antwort {
        aktion_id: "a1",
        von_name: None,
        von_adresse: "ich@x.de",
        an: &gut,
        betreff: "Termin",
        text: "Passt.",
        signatur: Some("Bastian"),
        antwort_auf: Some("<m1@b.de>"),
        kette: &[],
        am: 1_797_000_000_000,
    };
    let entwurf = antwort.bauen().unwrap();
    let mail = mail_parser::MessageParser::default()
        .parse(&entwurf.roh)
        .unwrap();
    assert_eq!(mail.message_id(), Some(ID));
    assert_eq!(mail.subject(), Some("Re: Termin"));
    assert!(mail.bcc().is_none());
    assert_eq!(
        mail.body_text(0).unwrap().replace("\r\n", "\n").trim_end(),
        "Passt.\n\n-- \nBastian"
    );
    assert_eq!(mail.parts().len(), 1, "nur Text");

    for schlecht in [
        Antwort {
            an: &[],
            ..antwort.clone()
        },
        Antwort {
            an: &boese,
            ..antwort.clone()
        },
        Antwort {
            text: " \n",
            ..antwort.clone()
        },
    ] {
        assert!(matches!(schlecht.bauen(), Err(Fehler::Eingabe { .. })));
    }
}

fn ordner(pfad: &str, rolle: &str) -> mail_proto::Folder {
    mail_proto::Folder {
        path: pfad.into(),
        name: pfad.into(),
        delimiter: '/',
        parent: None,
        total: 0,
        unread: 0,
        role: Some(rolle.into()),
        uidvalidity: Some(1),
        highestmodseq: None,
    }
}

/// Ein Konto mit Entwürfe-Ordner, dessen Suche nur „unklar" sagt — wie
/// Stalwart bei einem vollen Ordner.
pub(crate) fn entwuerfe_ohne_sichere_suche() -> Testpostfach {
    let mut post = Testpostfach::neu();
    post.suche_blind = true;
    post.ordner = Some(vec![ordner("INBOX", "inbox"), ordner("Drafts", "drafts")]);
    post
}

/// Füllt so viele fremde Entwürfe ein, dass die neuesten Kopfzeilen nicht
/// den ganzen Ordner zeigen.
pub(crate) async fn mehr_als_eine_seite(post: &Testpostfach) {
    for nummer in 0..=NACHSEHEN_IN {
        let roh = format!("Message-ID: <anderer-{nummer}@rustymail>\r\n\r\nx\r\n");
        post.append("Drafts", roh.as_bytes(), 0, &[])
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn nicht_gefunden_und_nicht_alles_befragt_ist_unklar() {
    let post = entwuerfe_ohne_sichere_suche();
    mehr_als_eine_seite(&post).await;
    assert_eq!(liegt(&post, ID).await.unwrap(), Lage::Unklar);
}

#[tokio::test]
async fn nicht_gefunden_und_der_ganze_ordner_befragt_ist_nicht_da() {
    let post = entwuerfe_ohne_sichere_suche();
    assert_eq!(liegt(&post, ID).await.unwrap(), Lage::NichtDa);
}

#[tokio::test]
async fn in_den_neuesten_kopfzeilen_gefunden_ist_da() {
    let post = entwuerfe_ohne_sichere_suche();
    post.append("Drafts", ROH, 0, &[]).await.unwrap();
    assert_eq!(liegt(&post, ID).await.unwrap(), Lage::Da);
}

#[tokio::test]
async fn ohne_entwuerfe_ordner_ist_nicht_da() {
    let mut post = entwuerfe_ohne_sichere_suche();
    post.ordner = Some(vec![ordner("INBOX", "inbox")]);
    assert_eq!(liegt(&post, ID).await.unwrap(), Lage::NichtDa);
}
