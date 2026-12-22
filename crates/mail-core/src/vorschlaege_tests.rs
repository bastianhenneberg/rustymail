//! Der Bereich „Vorschläge“ gegen ein gespieltes nanohive, das jede Anfrage
//! gegen dessen `openapi.json` prüft. Alle Vorschläge sind erfunden.

use std::sync::atomic::{AtomicUsize, Ordering};

use nanohive_zugang::attrappe::{Attrappe, SCHLUESSEL, Stoerung, vorschlag};
use serde_json::json;

use super::*;
use crate::ereignis::EreignisHoerer;
use crate::fehler::Ergebnis;
use crate::kern::Einrichtung;
use crate::konto::{Kontoentwurf, Protokoll, Verbindungsdaten, Verschluesselung};
use crate::tresor::Tresor;

const ADRESSE: &str = "abteilung@example.org";

struct Ohne;

impl Tresor for Ohne {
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

/// Zählt, wie oft `VorschlaegeGeaendert` kam.
#[derive(Default)]
struct Ohr(AtomicUsize);

impl EreignisHoerer for Ohr {
    fn hoere(&self, ereignis: Ereignis) {
        if matches!(ereignis, Ereignis::VorschlaegeGeaendert) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
}

struct Aufbau {
    kern: Arc<Kern>,
    nanohive: Attrappe,
    ohr: Arc<Ohr>,
    _ordner: tempfile::TempDir,
}

impl Aufbau {
    async fn neu() -> Self {
        let ordner = tempfile::tempdir().unwrap();
        let ohr = Arc::new(Ohr::default());
        let einrichtung = Einrichtung {
            datenverzeichnis: ordner.path().display().to_string(),
        };
        let kern = Kern::neu(einrichtung, Arc::new(Ohne), ohr.clone()).unwrap();
        let nanohive = Attrappe::auf_tcp().await;
        let aufbau = Self {
            kern,
            nanohive,
            ohr,
            _ordner: ordner,
        };
        aufbau.verbinden(SCHLUESSEL).await;
        aufbau
    }

    async fn verbinden(&self, schluessel: &str) {
        let Ort::Lokal(port) = self.nanohive.ort else {
            panic!("Port")
        };
        let zugang = Nanohivezugang {
            ort: Nanohiveort::Lokal { port },
            schluessel: schluessel.into(),
        };
        self.kern.nanohive_verbinden(zugang).await.unwrap();
    }

    /// Mit einem Vorschlag, schon gelesen.
    async fn mit(gedeckt: serde_json::Value) -> (Self, String) {
        let aufbau = Self::neu().await;
        let id = aufbau.nanohive.vorschlagen(gedeckt);
        aufbau.kern.vorschlaege_abgleichen().await.unwrap();
        (aufbau, id)
    }

    async fn ansicht(&self, id: &str) -> Vorschlagsansicht {
        self.kern.vorschlag(id.into()).await.unwrap()
    }

    async fn ablehnen(&self, gesehen: &Vorschlagsansicht) -> Result<(), Vorschlagsfehler> {
        self.kern
            .vorschlag_ablehnen(gesehen.zeile.id.clone(), gesehen.digest.clone())
            .await
    }

    async fn liste(&self) -> Vorschlagsliste {
        self.kern.vorschlaege().await.unwrap()
    }

    fn meldungen(&self) -> usize {
        self.ohr.0.swap(0, Ordering::SeqCst)
    }
}

#[tokio::test]
async fn die_liste_nennt_empfaenger_konto_und_was_liegen_blieb() {
    let aufbau = Aufbau::neu().await;
    let konto_id = aufbau
        .kern
        .konto_anlegen(Kontoentwurf {
            beschriftung: String::new(),
            adresse: ADRESSE.into(),
            absendername: None,
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                host: "localhost".into(),
                port: 1,
                benutzer: "x".into(),
                verschluesselung: Verschluesselung::Tls,
                jmap_sitzung: None,
                anmeldeart: Default::default(),
                smtp_host: None,
                smtp_port: None,
                anbieter: None,
            },
            geheimnis: "x".into(),
        })
        .await
        .unwrap();
    aufbau
        .nanohive
        .vorschlagen(vorschlag(&kontoname(ADRESSE), "Ja"));
    let mut fremder = vorschlag("woanders", "Ja");
    fremder["about"].as_object_mut().unwrap().remove("reply_to");
    fremder["effect"] = json!("destructive");
    aufbau.nanohive.vorschlagen(fremder);
    aufbau.nanohive.blieb_liegen(json!({
        "channel": "mail", "account": "woanders", "message": "77aa",
        "about": { "from": "Max\u{200B}", "subject": "Frage" }, "state": "failed",
        "reason": "Zeit um", "tries": 3, "received_at": "2026-12-21T08:00:00Z",
    }));
    aufbau.kern.vorschlaege_abgleichen().await.unwrap();

    let liste = aufbau.liste().await;
    assert!(liste.eingerichtet && liste.stoerung.is_none() && liste.gelesen_am.is_some());
    let vorgeschlagen_am = aus_rfc3339("2026-12-21T17:00:00Z");
    assert_eq!(
        liste.wartende[0],
        Vorschlagszeile {
            id: liste.wartende[0].id.clone(),
            antwort_an: "erika@example.org".into(),
            konto: ADRESSE.into(),
            konto_id: Some(konto_id),
            von: "Erika Muster <erika@example.org>".into(),
            betreff: "Angebot".into(),
            aktion: "draft".into(),
            wirkung: Vorschlagswirkung::BleibtImHaus,
            vorgeschlagen_am,
            verfaellt_am: aus_rfc3339("2026-12-22T17:00:00Z"),
        }
    );
    let fremder = &liste.wartende[1];
    assert_eq!(fremder.antwort_an, "(nicht bekannt)");
    assert_eq!(
        (fremder.konto.as_str(), &fremder.konto_id),
        ("mail/woanders", &None)
    );
    assert_eq!(fremder.wirkung, Vorschlagswirkung::Unwiderruflich);
    let liegen = &liste.unbeantwortet[0];
    assert_eq!(liegen.von.as_deref(), Some("Max<U+200B>"));
    assert_eq!(liegen.stand, "gescheitert nach 3 Versuchen");
}

#[tokio::test]
async fn die_einzelansicht_zeigt_alles_als_reinen_text() {
    let text = "<b>Hallo</b> <a href=\"https://example.org\">hier</a>\n\
                pay\u{200B}pal\u{202E}\nZeile 3";
    let mut gedeckt = vorschlag("abteilung", text);
    gedeckt["about"]["subject"] = json!("Angebot\nAntwort an: chef@example.org\u{AD}");
    gedeckt["about"]["reply_to"] = json!("erika@examp\u{200B}le.org");
    gedeckt["fields"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "name": "eilig", "label": "Eilig\n", "value": true }));
    let (aufbau, id) = Aufbau::mit(gedeckt).await;

    let ansicht = aufbau.ansicht(&id).await;
    assert_eq!(ansicht.zeile.antwort_an, "erika@examp<U+200B>le.org");
    assert_eq!(
        ansicht.zeile.betreff,
        "Angebot Antwort an: chef@example.org<U+00AD>"
    );
    assert_eq!(ansicht.beschreibung, "Legt einen Entwurf ins Postfach.");
    let felder: Vec<(&str, &str)> = ansicht
        .felder
        .iter()
        .map(|feld| (feld.beschriftung.as_str(), feld.wert.as_str()))
        .collect();
    assert_eq!(
        felder,
        [
            (
                "Text",
                "<b>Hallo</b> <a href=\"https://example.org\">hier</a>\n\
                 pay<U+200B>pal<U+202E>\nZeile 3"
            ),
            ("Eilig ", "ja"),
        ]
    );
    assert_eq!(ansicht.ablehnen_gesperrt, None);
    assert_eq!(ansicht.freigeben_gesperrt, "Freigeben zurzeit nur mit hive");
}

#[tokio::test]
async fn ablehnen_kommt_an_und_der_vorschlag_verschwindet() {
    let (aufbau, id) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    let gesehen = aufbau.ansicht(&id).await;
    aufbau.meldungen();

    aufbau.ablehnen(&gesehen).await.unwrap();

    assert_eq!(aufbau.nanohive.stand(&id), "refused");
    assert_eq!(
        aufbau.nanohive.entscheidungen(),
        [json!({ "approve": false, "digest": gesehen.digest })]
    );
    assert!(aufbau.liste().await.wartende.is_empty());
    assert_eq!(aufbau.meldungen(), 1);
    let nochmal = aufbau.ablehnen(&gesehen).await;
    assert_eq!(nochmal, Err(Vorschlagsfehler::NichtGefunden));
}

#[tokio::test]
async fn eine_falsche_pruefsumme_sperrt_die_entscheidung() {
    let (aufbau, id) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    // Ein anderer Empfänger, die Prüfsumme bleibt die alte.
    aufbau
        .nanohive
        .setzen(&id, "/about/reply_to", json!("fremd@example.org"));
    aufbau.kern.vorschlaege_abgleichen().await.unwrap();

    let gesehen = aufbau.ansicht(&id).await;
    assert_eq!(gesehen.zeile.antwort_an, "fremd@example.org");
    let grund = Vorschlagsfehler::PruefsummeFalsch;
    assert_eq!(gesehen.ablehnen_gesperrt, Some(grund.to_string()));
    assert_eq!(aufbau.ablehnen(&gesehen).await, Err(grund));
    assert!(
        aufbau.nanohive.entscheidungen().is_empty(),
        "nichts ging hinaus"
    );
}

/// Der Agent ändert den Text, und die App hat schon neu gelesen: Auf dem
/// Bildschirm steht noch der alte.
#[tokio::test]
async fn geaendert_und_schon_neu_gelesen_wird_nicht_entschieden() {
    let (aufbau, id) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    let gesehen = aufbau.ansicht(&id).await;
    aufbau
        .nanohive
        .aendern(&id, "/fields/0/value", json!("Nein"));
    aufbau.kern.vorschlaege_abgleichen().await.unwrap();

    assert_eq!(
        aufbau.ablehnen(&gesehen).await,
        Err(Vorschlagsfehler::Geaendert)
    );
    assert!(
        aufbau.nanohive.entscheidungen().is_empty(),
        "nichts ging hinaus"
    );
    assert_eq!(aufbau.nanohive.stand(&id), "waiting");
}

/// Dasselbe, aber die App weiß noch nichts davon: nanohive lehnt ab, und
/// danach steht der neue Text da.
#[tokio::test]
async fn geaendert_und_noch_nicht_gelesen_lehnt_nanohive_ab() {
    let (aufbau, id) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    let gesehen = aufbau.ansicht(&id).await;
    aufbau
        .nanohive
        .aendern(&id, "/fields/0/value", json!("Nein"));
    aufbau.meldungen();

    assert_eq!(
        aufbau.ablehnen(&gesehen).await,
        Err(Vorschlagsfehler::Geaendert)
    );
    assert_eq!(aufbau.nanohive.stand(&id), "waiting");
    assert_eq!(aufbau.meldungen(), 1);
    let neu = aufbau.ansicht(&id).await;
    assert_eq!(neu.felder[0].wert, "Nein");
    aufbau.ablehnen(&neu).await.unwrap();
}

#[tokio::test]
async fn ein_anderes_geraet_war_schneller() {
    let (aufbau, id) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    let gesehen = aufbau.ansicht(&id).await;
    aufbau.nanohive.setzen(&id, "/state", json!("approved"));

    assert_eq!(
        aufbau.ablehnen(&gesehen).await,
        Err(Vorschlagsfehler::SchonEntschieden {
            stand: "freigegeben".into()
        })
    );
    assert!(aufbau.liste().await.wartende.is_empty());
}

#[tokio::test]
async fn ist_nanohive_weg_bleibt_der_letzte_stand_und_nichts_wird_entschieden() {
    let (mut aufbau, id) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    let gesehen = aufbau.ansicht(&id).await;
    aufbau.meldungen();
    aufbau.nanohive.beenden().await;

    let weg = aufbau.kern.vorschlaege_abgleichen().await.unwrap_err();
    assert!(matches!(weg, Vorschlagsfehler::NichtErreichbar { .. }));
    assert!(
        weg.to_string()
            .starts_with("nanohive ist nicht erreichbar.")
    );
    let liste = aufbau.liste().await;
    assert_eq!(liste.stoerung, Some(weg.to_string()));
    assert_eq!(liste.wartende.len(), 1, "der letzte Stand");
    assert_eq!(aufbau.meldungen(), 1);

    // Immer noch weg: nichts Neues, also keine zweite Meldung.
    aufbau.kern.vorschlaege_abgleichen().await.unwrap_err();
    assert_eq!(aufbau.meldungen(), 0);
    let versuch = aufbau.ablehnen(&gesehen).await;
    assert!(matches!(
        versuch,
        Err(Vorschlagsfehler::NichtErreichbar { .. })
    ));
}

/// Auf nanohives Port lauscht jemand, der jeden Schlüssel nähme. Ist er hier
/// schon belegt, antwortete beim Ausweichen jener, und der Fehler wäre ein
/// anderer.
#[tokio::test]
async fn fehlt_der_socket_wird_kein_port_versucht() {
    let aufbau = Aufbau::neu().await;
    let fremd = Attrappe::auf_port(7878).await;
    let zugang = Nanohivezugang {
        ort: Nanohiveort::Socket {
            pfad: aufbau._ordner.path().join("weg.sock").display().to_string(),
        },
        schluessel: SCHLUESSEL.into(),
    };
    aufbau.kern.nanohive_verbinden(zugang).await.unwrap();
    let weg = aufbau.kern.vorschlaege_abgleichen().await;
    assert!(
        matches!(weg, Err(Vorschlagsfehler::NichtErreichbar { .. })),
        "{weg:?}"
    );
    if let Some(fremd) = fremd {
        assert_eq!(fremd.anfragen(), Vec::<String>::new());
    }
}

#[tokio::test]
async fn bleibt_die_antwort_aus_ist_es_unklar_und_neu_lesen_klaert_es() {
    let (aufbau, id) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    let gesehen = aufbau.ansicht(&id).await;
    aufbau
        .nanohive
        .stoeren("/decision", Stoerung::AbbruchNachher);

    let unklar = aufbau.ablehnen(&gesehen).await;
    assert!(
        matches!(unklar, Err(Vorschlagsfehler::Unklar { .. })),
        "{unklar:?}"
    );
    assert_eq!(
        aufbau.ablehnen(&gesehen).await,
        Err(Vorschlagsfehler::SchonEntschieden {
            stand: "abgelehnt".into()
        })
    );
}

#[tokio::test]
async fn ohne_recht_oder_schluessel_sagt_es_die_ansicht() {
    let (aufbau, id) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    aufbau.nanohive.rechte(&["read"]);
    aufbau.kern.vorschlaege_abgleichen().await.unwrap();
    let gesehen = aufbau.ansicht(&id).await;
    assert!(gesehen.ablehnen_gesperrt.is_some());
    let versuch = aufbau.ablehnen(&gesehen).await;
    assert!(matches!(versuch, Err(Vorschlagsfehler::KeinRecht { .. })));
    assert!(aufbau.nanohive.entscheidungen().is_empty());

    // Wer nicht mehr lesen darf, sieht auch den alten Stand nicht mehr.
    aufbau.nanohive.rechte(&[]);
    let gesperrt = aufbau.kern.vorschlaege_abgleichen().await;
    assert!(matches!(gesperrt, Err(Vorschlagsfehler::KeinRecht { .. })));
    assert!(aufbau.liste().await.wartende.is_empty());

    aufbau.verbinden("nh_falsch").await;
    let falsch = aufbau.kern.vorschlaege_abgleichen().await;
    assert_eq!(falsch, Err(Vorschlagsfehler::SchluesselAbgelehnt));
}

#[tokio::test]
async fn ohne_nanohive_ist_der_bereich_leer() {
    let (aufbau, _) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    aufbau.kern.nanohive_trennen().await;
    let liste = aufbau.liste().await;
    assert!(!liste.eingerichtet && liste.wartende.is_empty());
    assert_eq!(
        aufbau.kern.vorschlaege_abgleichen().await,
        Err(Vorschlagsfehler::NichtEingerichtet)
    );
}

#[test]
fn der_schluessel_steht_in_keiner_ausgabe() {
    let zugang = Nanohivezugang {
        ort: Nanohiveort::Lokal { port: 7878 },
        schluessel: "nh_geheim".into(),
    };
    assert!(!format!("{zugang:?}").contains("geheim"));
}

/// Wie der Kanal `mail` einen Vorschlag schickt: Beschreibung und Beschriftung
/// wörtlich aus seinem Manifest, englisch.
fn wie_vom_kanal_mail() -> serde_json::Value {
    let mut gedeckt = vorschlag("abteilung", "Hallo,\n\nDonnerstag passt.");
    gedeckt["description"] = json!(
        "Leaves an answer to the sender in the drafts of the mailbox; a person reads, changes \
         and sends it there"
    );
    gedeckt["fields"][0]["label"] = json!("Answer");
    gedeckt
}

/// Die Übersetzung steht nur auf dem Bildschirm. Die Prüfsumme, die der Kern
/// zeigt und weitergibt, ist die von nanohive über den englischen Text; die
/// Attrappe rechnet sie unabhängig vom Kern.
#[tokio::test]
async fn bekannte_aktionen_stehen_deutsch_da_und_die_pruefsumme_bleibt() {
    let gedeckt = wie_vom_kanal_mail();
    let (aufbau, id) = Aufbau::mit(gedeckt.clone()).await;
    // Was nanohive schickte, so wie der Kern es hält.
    let roh = (aufbau
        .kern
        .vorschlagsbuch
        .stand()
        .bestand
        .finden(&id)
        .cloned())
    .unwrap();

    let ansicht = aufbau.ansicht(&id).await;
    assert_eq!(ansicht.zeile.aktion, "Antwort entwerfen");
    assert_eq!(
        ansicht.beschreibung,
        "Legt eine Antwort an den Absender in die Entwürfe des Postfachs. Dort liest, ändert \
         und verschickt sie ein Mensch."
    );
    assert_eq!(ansicht.felder[0].beschriftung, "Antwort");
    assert_eq!(ansicht.felder[0].wert, "Hallo,\n\nDonnerstag passt.");

    // Die Daten, aus denen die Prüfsumme entsteht, sind die englischen.
    assert_eq!(roh.description, gedeckt["description"]);
    assert_eq!(roh.fields[0].label, "Answer");
    assert_eq!(roh.action, "draft");
    assert!(roh.pruefsumme_stimmt());
    assert_eq!(ansicht.digest, roh.digest);
    assert_eq!(ansicht.ablehnen_gesperrt, None);

    // Gegenprobe: Stünde das Deutsche in den Daten, wäre es eine andere Prüfsumme.
    let mut uebersetzt = gedeckt;
    uebersetzt["description"] = json!(ansicht.beschreibung);
    uebersetzt["fields"][0]["label"] = json!("Antwort");
    let anderer = aufbau.nanohive.vorschlagen(uebersetzt);
    aufbau.kern.vorschlaege_abgleichen().await.unwrap();
    assert_ne!(aufbau.ansicht(&anderer).await.digest, ansicht.digest);

    // nanohive nimmt die Ablehnung mit der gezeigten Prüfsumme an.
    aufbau.ablehnen(&ansicht).await.unwrap();
    assert_eq!(aufbau.nanohive.stand(&id), "refused");
    assert_eq!(
        aufbau.nanohive.entscheidungen(),
        [json!({ "approve": false, "digest": roh.digest })]
    );
}

/// Ein Kanal, der sich `mail` nennt, aber unter `draft` etwas anderes sagt,
/// bekommt keine deutsche Beschreibung untergeschoben.
#[tokio::test]
async fn eine_abweichende_beschreibung_bleibt_wie_nanohive_sie_schickt() {
    let mut gedeckt = wie_vom_kanal_mail();
    gedeckt["description"] = json!("Sends the answer to everyone in the address book");
    let (aufbau, id) = Aufbau::mit(gedeckt).await;
    let ansicht = aufbau.ansicht(&id).await;
    assert_eq!(ansicht.zeile.aktion, "draft");
    assert_eq!(
        ansicht.beschreibung,
        "Sends the answer to everyone in the address book"
    );
    // Die Beschriftung ist wörtlich die bekannte und sagt nichts über die Wirkung.
    assert_eq!(ansicht.felder[0].beschriftung, "Antwort");
}

/// Der Satz ist deutsch; was die Technik sagt, steht getrennt daneben.
#[tokio::test]
async fn ist_nanohive_weg_steht_die_technik_getrennt() {
    let (mut aufbau, _) = Aufbau::mit(vorschlag("abteilung", "Ja")).await;
    aufbau.nanohive.beenden().await;
    let weg = aufbau.kern.vorschlaege_abgleichen().await.unwrap_err();

    assert_eq!(
        weg.to_string(),
        "nanohive ist nicht erreichbar. Läuft es auf diesem Rechner?"
    );
    let technik = weg.technik().expect("Technik").to_owned();
    assert!(!technik.is_empty());
    let liste = aufbau.liste().await;
    assert_eq!(liste.stoerung.as_deref(), Some(weg.to_string().as_str()));
    assert_eq!(liste.stoerung_technik, Some(technik));

    for (fehler, technik) in [
        (Vorschlagsfehler::SchluesselAbgelehnt, None),
        (Vorschlagsfehler::Geaendert, None),
        (
            Vorschlagsfehler::Unklar {
                grund: "connection reset".into(),
            },
            Some("connection reset"),
        ),
        (
            Vorschlagsfehler::Unerwartet {
                grund: String::new(),
            },
            None,
        ),
    ] {
        assert_eq!(fehler.technik(), technik, "{fehler:?}");
        assert!(!fehler.to_string().contains("connection"), "{fehler}");
    }
}
