use super::*;

fn ablage(ort: &tempfile::TempDir) -> Ablage {
    Ablage::oeffnen(&ort.path().join("kanal.sqlite3")).unwrap()
}

fn mail(kennung: &str) -> Eingangsmail {
    Eingangsmail {
        kennung: kennung.into(),
        merkmal: format!("merkmal-{kennung}"),
    }
}

fn stelle(marke: &str, offen: &[&str], bekannte: &[&str]) -> Eingangsstelle {
    Eingangsstelle {
        pfad: "INBOX".into(),
        bestand: Some(7),
        marke: Some(marke.into()),
        offen: offen.iter().map(|kennung| mail(kennung)).collect(),
        bekannte: bekannte
            .iter()
            .map(|kennung| ((*kennung).to_owned(), format!("merkmal-{kennung}")))
            .collect(),
    }
}

const RUNDE: Eingangsrunde = Eingangsrunde {
    neue: 2,
    neu_nummeriert: false,
};

#[test]
fn die_stelle_steht_nach_einem_absturz_wieder_da() {
    let ort = tempfile::tempdir().unwrap();
    let db = ablage(&ort);
    db.konto_aufnehmen("k", "a@b.example").unwrap();
    assert_eq!(db.stelle("k").unwrap(), None);
    db.einschalten("k", Some("m"), None, &stelle("5", &["4"], &["1", "2"]))
        .unwrap();
    let mut da = stelle("8", &["4", "6", "7"], &["1", "2"]);
    assert!(db.runde_merken("k", 1, &da, RUNDE).unwrap());
    assert!(
        db.abschliessen("k", 1, &mail("4"), &Abschluss::Weg)
            .unwrap()
    );
    da.weg(&mail("4"));
    let beiseite = Abschluss::Beiseite {
        id: None,
        betreff: None,
        grund: "zu groß".into(),
    };
    assert!(db.abschliessen("k", 1, &mail("6"), &beiseite).unwrap());
    da.erledigt(&mail("6"));
    // Ohne aufzuräumen.
    std::mem::forget(db);

    let db = ablage(&ort);
    assert_eq!(db.stelle("k").unwrap().unwrap(), da);
    assert_eq!(db.offen("k").unwrap(), 1);
    assert_eq!(db.beiseite("k").unwrap()[0].grund, "zu groß");

    let neu = stelle("3", &["2"], &["1"]);
    let runde = Eingangsrunde {
        neue: 1,
        neu_nummeriert: true,
    };
    assert!(db.runde_merken("k", 1, &neu, runde).unwrap());
    assert_eq!(db.stelle("k").unwrap().unwrap(), neu);
}

#[test]
fn eine_runde_von_vor_dem_abschalten_aendert_nichts_mehr() {
    let ort = tempfile::tempdir().unwrap();
    let db = ablage(&ort);
    db.konto_aufnehmen("k", "a@b.example").unwrap();
    db.einschalten("k", Some("m"), None, &stelle("5", &["4"], &[]))
        .unwrap();
    // Ein zweiter Prozess, wie der Befehl neben dem Dienst.
    let befehl = ablage(&ort);
    assert!(befehl.ausschalten("k", None, "von Hand").unwrap());
    assert!(!db.gilt("k", 1).unwrap());
    let alt = stelle("8", &["4", "6", "7"], &[]);
    assert!(!db.runde_merken("k", 1, &alt, RUNDE).unwrap());

    let neu = stelle("20", &[], &["19"]);
    befehl.einschalten("k", Some("n"), None, &neu).unwrap();
    assert!(!db.runde_merken("k", 1, &alt, RUNDE).unwrap());
    let uebergeben = Abschluss::Uebergeben("x".into());
    assert!(!db.abschliessen("k", 1, &mail("4"), &uebergeben).unwrap());
    assert!(!db.ausschalten("k", Some(1), "Marke weg").unwrap());
    assert!(db.gilt("k", 2).unwrap());
    assert_eq!(db.stelle("k").unwrap().unwrap(), neu);
}

fn zettel(id: &str, absender: Option<&str>, message_id: &str, kette: &[&str]) -> Merkzettel {
    Merkzettel {
        id: id.into(),
        absender: absender.map(str::to_owned),
        antwort: Antwortziel {
            an: "a@b.example".into(),
            betreff: "Hallo".into(),
            message_id: Some(message_id.into()),
            kette: kette.iter().map(ToString::to_string).collect(),
        },
    }
}

#[test]
fn nur_wer_bewiesen_teilnahm_kommt_in_ein_gespraech_zurueck() {
    let ort = tempfile::tempdir().unwrap();
    let db = ablage(&ort);
    let (anna, eva) = (Some("anna@a.example"), Some("eva@e.example"));
    let gehoert = |konto: &str, zettel: &Merkzettel| db.merken(konto, zettel).unwrap();

    assert_eq!(gehoert("a", &zettel("1", anna, "m1", &[])), "1");
    let antwort = zettel("2", anna, "m2", &["m1", "unsere"]);
    assert_eq!(gehoert("a", &antwort), "1");
    assert_eq!(gehoert("a", &antwort), "1", "noch einmal gesagt, dasselbe");
    assert_eq!(gehoert("a", &zettel("3", anna, "m3", &["m2"])), "1");

    assert_eq!(gehoert("a", &zettel("4", eva, "m4", &["m1"])), "4");
    assert_eq!(gehoert("a", &zettel("5", None, "m5", &["m1"])), "5");
    assert_eq!(gehoert("b", &zettel("6", anna, "m6", &["m1"])), "6");
    // Eine Mail von Eva unter der Message-Id von Anna lockt Anna nicht weg.
    assert_eq!(gehoert("a", &zettel("7", eva, "m1", &[])), "7");
    assert_eq!(gehoert("a", &zettel("8", anna, "m8", &["m1"])), "1");
    // Die erste war nicht bewiesen, also kommt niemand zu ihr zurück.
    assert_eq!(gehoert("a", &zettel("9", None, "m9", &[])), "9");
    assert_eq!(gehoert("a", &zettel("10", anna, "m10", &["m9"])), "10");
}

#[test]
fn das_antwortziel_gilt_neunzig_tage_die_id_laenger() {
    let ort = tempfile::tempdir().unwrap();
    let db = ablage(&ort);
    let alt = zettel("1", None, "m1", &[]);
    db.merken("a", &alt).unwrap();
    db.abschliessen("a", 0, &mail("1"), &Abschluss::Uebergeben("1".into()))
        .unwrap();
    assert_eq!(db.antwortziel("a", "1").unwrap(), Some(alt.antwort));
    db.verbindung()
        .execute("UPDATE mails SET am = am - ?1", [ANTWORT_BLEIBT_MS + 1])
        .unwrap();
    db.merken("a", &zettel("2", None, "m2", &[])).unwrap();
    assert_eq!(db.antwortziel("a", "1").unwrap(), None);
    assert!(db.ist_uebergeben("a", "1").unwrap());
}

#[test]
fn ein_kontoname_passt_zu_nanohive_und_haengt_nur_an_der_adresse() {
    let name = kontoname("Info@Example.org");
    assert!(name.starts_with("info_example.org-"), "{name}");
    assert_eq!(name, kontoname(" info@example.org "));
    assert_ne!(kontoname("a+b@c.example"), kontoname("a_b@c.example"));
    let lang = kontoname(&format!("{}@ü.example", "x".repeat(200)));
    assert_eq!(lang.len(), 64);
    assert!(
        lang.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    );
}

#[test]
fn eine_neuere_datenbank_bleibt_unberuehrt() {
    let ort = tempfile::tempdir().unwrap();
    ablage(&ort)
        .verbindung()
        .pragma_update(None, "user_version", WANDERUNGEN.len() as i64 + 1)
        .unwrap();
    assert!(Ablage::oeffnen(&ort.path().join("kanal.sqlite3")).is_err());
}

/// Ein Bestand, wie ihn die Fassung ohne Schreiber hinterließ.
#[test]
fn ein_bestand_ohne_schreiber_laeuft_weiter_und_beweist_nichts() {
    for server in [None, Some("mx.example.org")] {
        let ort = tempfile::tempdir().unwrap();
        let alt = Connection::open(ort.path().join("kanal.sqlite3")).unwrap();
        alt.execute_batch(WANDERUNGEN[0]).unwrap();
        alt.pragma_update(None, "user_version", 1).unwrap();
        alt.execute(
            "INSERT INTO konten (konto_id, name, adresse, an, einschaltung, seit, marke,
                 empfangsserver, stand, stand_am)
             VALUES ('k', 'n', 'a@b.example', 1, 3, 5, 'm', ?1, 'ok', 6)",
            [server],
        )
        .unwrap();
        alt.execute_batch(
            "INSERT INTO stellen VALUES ('k', 'INBOX', 7, '8');
             INSERT INTO offene (konto_id, kennung, merkmal) VALUES ('k', '4', 'merkmal-4');
             INSERT INTO bekannte VALUES ('k', '1', 'merkmal-1');",
        )
        .unwrap();
        // Von eben: Was älter ist als 90 Tage, vergisst `merken` ohnehin.
        alt.execute(
            "INSERT INTO mails VALUES ('k', 'x', ?1, 'g', 'm1', 'anna@a.example', '{}', 1)",
            [jetzt_ms()],
        )
        .unwrap();
        drop(alt);

        let db = ablage(&ort);
        let konto = db.konto("k").unwrap().unwrap();
        assert_eq!(
            konto,
            Kanalkonto {
                konto_id: "k".into(),
                name: "n".into(),
                adresse: "a@b.example".into(),
                an: true,
                einschaltung: 3,
                seit: Some(5),
                aus_grund: None,
                marke: Some("m".into()),
                empfangsserver: server.map(str::to_owned),
                schreiber: None,
                stand: Some("ok".into()),
                stand_grund: None,
                stand_am: Some(6),
                ab: None,
                erbt: None,
                vorgeraet: None,
                hinweis: None,
            }
        );
        assert_eq!(konto.zeuge(), None);
        assert_eq!(db.stelle("k").unwrap(), Some(stelle("8", &["4"], &["1"])));
        assert!(db.gilt("k", 3).unwrap());
        assert!(db.ist_uebergeben("k", "x").unwrap());
        // Was die alte Regel bewies, öffnet kein Gespräch mehr.
        let antwort = zettel("y", Some("anna@a.example"), "m2", &["m1"]);
        assert_eq!(db.merken("k", &antwort).unwrap(), "y");
        // Die Wanderung läuft genau einmal.
        drop(db);
        let folge = zettel("z", Some("anna@a.example"), "m3", &["m2"]);
        assert_eq!(ablage(&ort).merken("k", &folge).unwrap(), "y");
    }
}

#[test]
fn ein_zeuge_bleibt_bis_ein_anderer_gesetzt_wird() {
    let ort = tempfile::tempdir().unwrap();
    let db = ablage(&ort);
    db.konto_aufnehmen("k", "a@b.example").unwrap();
    let an = |zeuge| {
        db.einschalten("k", None, zeuge, &Eingangsstelle::default())
            .unwrap();
        db.konto("k").unwrap().unwrap()
    };
    assert_eq!(an(None).zeuge(), None);
    let stalwart = Some((Schreiber::Stalwart, "mx.example.org"));
    assert_eq!(an(Some(("mx.example.org", "stalwart"))).zeuge(), stalwart);
    assert_eq!(an(None).zeuge(), stalwart);
    // Ein Name, den diese Fassung nicht kennt, beweist nichts.
    assert_eq!(an(Some(("mx.example.org", "anderer"))).zeuge(), None);
    db.zeuge_setzen("k", ("mx2.example.org", "stalwart"))
        .unwrap();
    assert_eq!(
        db.konto("k").unwrap().unwrap().zeuge(),
        Some((Schreiber::Stalwart, "mx2.example.org"))
    );
}
