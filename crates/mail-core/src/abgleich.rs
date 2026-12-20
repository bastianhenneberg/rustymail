//! Kopfzeilen holen, zu Gesprächen zuordnen, speichern.
//!
//! Die Trennung, auf die es ankommt: **Hier** redet jemand mit dem Server,
//! und **nur hier**. Die Gesprächsliste liest ausschliesslich aus der
//! Datenbank. Eine Liste, die selbst ins Netz greift, hat nichts zu zeigen,
//! wenn das Netz fehlt — und sie zeigt beim Blättern Lücken, sobald jemand
//! anderes im Postfach etwas verschiebt.

use std::collections::HashSet;

use mail_proto::{Aenderungen, Flagge, Kopfzeilen, Stand};
use mail_store::{Bezuege, Flaggenstand, Nachrichtenzeile, Ordnerstand, Speicher, Speicherfehler};
use mail_sync::threading::{self, BekannteGespraeche, Eingang};

use crate::ereignis::NeueNachricht;
use crate::gegenueber;

/// Wie weit der Betreff-Rückfall schauen darf: vier Wochen vor und nach der
/// Nachricht.
///
/// Ohne Grenze hängt eine Antwort mit dem Betreff „Angebot" an dem Vorgang,
/// der zufällig als Erstes so hiess — auch wenn der zwei Jahre alt ist.
const BETREFF_FENSTER_MS: i64 = 28 * 24 * 60 * 60 * 1000;

/// Was die Datenbank schon weiss. Der eigene Stapel muss hier NICHT
/// nachgehalten werden — `gruppieren` rechnet den Stapel als Ganzes und
/// kennt seine Mitglieder selbst.
struct Gedaechtnis<'a> {
    speicher: &'a Speicher,
    jetzt_ms: i64,
}

impl BekannteGespraeche for Gedaechtnis<'_> {
    fn nach_message_id(&self, message_id: &str) -> Option<String> {
        self.speicher.thread_nach_message_id(message_id).ok().flatten()
    }

    fn nach_betreff(&self, normalisierter_betreff: &str, gesendet_am: i64) -> Option<String> {
        self.speicher
            .thread_nach_betreff(
                normalisierter_betreff,
                // Eine Uhr, die vorgeht, macht die Nachricht nicht jünger.
                gesendet_am.min(self.jetzt_ms) - BETREFF_FENSTER_MS,
                gesendet_am + BETREFF_FENSTER_MS,
            )
            .ok()
            .flatten()
    }

    fn mit_bezug_auf(&self, message_id: &str) -> Vec<String> {
        self.speicher
            .threads_mit_bezug_auf(message_id)
            .unwrap_or_default()
    }
}

/// Was der Abgleich verändert hat. Noch liest es niemand — der Rückgabewert
/// steht hier, damit der Aufrufer es melden KANN, sobald die Oberfläche eine
/// Stelle dafür hat.
#[allow(dead_code)]
pub struct Ergebnis {
    pub geschrieben: usize,
    pub zusammengelegt: usize,
    /// Was vor diesem Stapel nicht im Ordner lag und ungelesen ist —
    /// ohne Entwürfe. Ob daraus eine Benachrichtigung wird, entscheidet
    /// der Kern (Eingang? erster Abgleich?).
    pub neu_ungelesen: Vec<NeueNachricht>,
}

/// Ordnet einen ganzen Stapel Kopfzeilen zu und schreibt ihn.
///
/// Der Stapel wird als Ganzes gerechnet, nicht Nachricht für Nachricht. Der
/// Unterschied ist nicht akademisch: Eine Antwort und ihre Ausgangsmail
/// tragen oft dieselbe Sekunde, und wer einzeln verarbeitet, hängt vom Zufall
/// der Reihenfolge ab. Genau daran ist die erste Fassung gescheitert — aus
/// drei Nachrichten wurden drei Gespräche statt zwei.
pub fn einordnen(
    speicher: &mut Speicher,
    konto_id: &str,
    ordner_id: &str,
    kopfzeilen: Vec<Kopfzeilen>,
    jetzt_ms: i64,
) -> Result<Ergebnis, mail_store::Speicherfehler> {
    let stapel: Vec<Eingang> = kopfzeilen
        .iter()
        .map(|kopf| Eingang {
            message_id: kopf.message_id.clone(),
            in_reply_to: kopf.in_reply_to.clone(),
            references: kopf.references.clone(),
            betreff: kopf.betreff.clone(),
            gesendet_am: kopf.gesendet_am,
        })
        .collect();

    // VOR dem Schreiben: Danach kennt der Bestand alles, und JMAP liefert
    // auch geänderte Nachrichten mit, die nicht neu sind.
    let bekannt: HashSet<String> = speicher.server_kennungen(ordner_id)?.into_iter().collect();

    let gruppierung = {
        let gedaechtnis = Gedaechtnis {
            speicher,
            jetzt_ms,
        };
        threading::gruppieren(&stapel, &gedaechtnis)
    };

    let zeilen: Vec<Nachrichtenzeile> = kopfzeilen
        .iter()
        .zip(&gruppierung.schluessel)
        .map(|(kopf, schluessel)| Nachrichtenzeile {
            // Die Kennung muss stabil sein: Derselbe Abgleich darf dieselbe
            // Nachricht nicht zweimal anlegen, und nach einem Neustart muss
            // sie wieder genauso heissen.
            id: format!("{ordner_id}/{}", kopf.kennung),
            konto_id: konto_id.to_owned(),
            ordner_id: ordner_id.to_owned(),
            server_kennung: kopf.kennung.clone(),
            message_id: kopf.message_id.as_deref().map(threading::saeubere_id),
            thread_schluessel: schluessel.clone(),
            betreff: kopf.betreff.clone(),
            betreff_normalisiert: threading::normalisiere_betreff(&kopf.betreff),
            von_name: kopf.von_name.clone(),
            von_adresse: kopf.von.clone(),
            gesendet_am: kopf.gesendet_am,
            groesse: kopf.groesse,
            flaggen: flaggen_als_text(&kopf.flaggen),
            gelesen: kopf.flaggen.contains(&Flagge::Gelesen),
            markiert: kopf.flaggen.contains(&Flagge::Markiert),
            // Braucht BODYSTRUCTURE und kommt mit dem Textkörper nach.
            hat_anhang: false,
            empfaenger: Some(gegenueber::als_json(
                &gegenueber::adressen(&kopf.an),
                &gegenueber::adressen(&kopf.kopie),
            )),
        })
        .collect();

    speicher.nachrichten_schreiben(&zeilen)?;
    bezuege_merken(speicher, ordner_id, &kopfzeilen)?;

    let mut zusammengelegt = 0;
    for (von, nach) in &gruppierung.zusammenlegen {
        zusammengelegt += speicher.threads_zusammenlegen(&[von.clone()], nach)?;
    }

    // Das Gespräch, wie es nach dem Zusammenlegen heisst — sonst öffnete
    // ein Klick auf die Benachrichtigung einen Schlüssel, den es nicht mehr
    // gibt.
    let endgueltig = |schluessel: &str| {
        gruppierung
            .zusammenlegen
            .iter()
            .find(|(von, _)| von == schluessel)
            .map_or_else(|| schluessel.to_owned(), |(_, nach)| nach.clone())
    };
    let neu_ungelesen = kopfzeilen
        .iter()
        .zip(&zeilen)
        .filter(|(kopf, _)| {
            !bekannt.contains(&kopf.kennung)
                && !kopf.flaggen.contains(&Flagge::Gelesen)
                && !kopf.flaggen.contains(&Flagge::Entwurf)
        })
        .map(|(kopf, zeile)| NeueNachricht {
            nachricht_id: zeile.id.clone(),
            thread_id: endgueltig(&zeile.thread_schluessel),
            von: kopf.von.clone(),
            betreff: kopf.betreff.clone(),
            gesendet_am: kopf.gesendet_am,
        })
        .collect();

    Ok(Ergebnis {
        geschrieben: zeilen.len(),
        zusammengelegt,
        neu_ungelesen,
    })
}

/// Merkt, worauf diese Nachrichten antworten — für den Fall, dass ihre
/// Ausgangsmail erst später nachgeholt wird.
pub fn bezuege_merken(
    speicher: &mut Speicher,
    ordner_id: &str,
    kopfzeilen: &[Kopfzeilen],
) -> Result<(), Speicherfehler> {
    let bezuege: Vec<Bezuege> = kopfzeilen
        .iter()
        .map(|kopf| Bezuege {
            server_kennung: kopf.kennung.clone(),
            message_ids: kopf
                .in_reply_to
                .iter()
                .chain(&kopf.references)
                .map(|wert| threading::saeubere_id(wert))
                .filter(|wert| !wert.is_empty())
                .collect(),
        })
        .collect();
    speicher.bezuege_schreiben(ordner_id, &bezuege)
}

/// Was ein Abgleich am lokalen Bestand verändert hat.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Angeglichen {
    /// Wie viele Kopfzeilen der Server geliefert hat — das, was übers Netz
    /// ging, nicht bloss was neu war.
    pub kopfzeilen: usize,
    /// Bekannte Nachrichten, deren Flaggen sich geändert haben.
    pub flaggen: usize,
    /// Lokal entfernte Nachrichten (beim Server gelöscht oder verschoben).
    pub entfernt: usize,
    /// Vorher unbekannt und ungelesen (siehe [`Ergebnis::neu_ungelesen`]).
    pub neu_ungelesen: Vec<NeueNachricht>,
}

/// Prüft die UIDVALIDITY, die der Server gerade meldet, gegen die gemerkte.
///
/// Gibt `Some((alt, geloescht))` zurück, wenn der Ordner verworfen wurde:
/// Jede gespeicherte UID zeigt dann auf eine andere Nachricht — oder auf
/// keine. Mit dem Ordner geht auch der Abgleichstand (siehe
/// `ordner_zuruecksetzen`), sonst überspränge der nächste Abgleich alles
/// unter einem UIDNEXT, das zu einem anderen Ordner gehört.
pub fn uidvalidity_pruefen(
    speicher: &Speicher,
    ordner_id: &str,
    vom_server: u32,
) -> Result<Option<(u32, usize)>, Speicherfehler> {
    match speicher.uidvalidity(ordner_id)? {
        Some(alt) if alt != vom_server => {
            let geloescht = speicher.ordner_zuruecksetzen(ordner_id, vom_server)?;
            Ok(Some((alt, geloescht)))
        }
        Some(_) => Ok(None),
        None => {
            speicher.uidvalidity_merken(ordner_id, vom_server)?;
            Ok(None)
        }
    }
}

/// Der volle Weg: eine Seite Kopfzeilen einordnen und den Stand merken.
///
/// `vollstaendig` heisst: Die Seite enthält ALLES, was im Ordner liegt (es
/// gibt keine weitere). Nur dann lässt sich aus ihr schliessen, dass eine
/// lokal bekannte Nachricht beim Server fehlt. Bei einer Teilseite liegt
/// das Fehlende vielleicht nur weiter hinten. Und ob der Ordner ganz auf dem
/// Gerät liegt, steht danach nur bei der vollen Seite fest: Hinter einer
/// Teilseite kann nach langer Abwesenheit eine Lücke klaffen.
pub fn seite_anwenden(
    speicher: &mut Speicher,
    konto_id: &str,
    ordner_id: &str,
    kopfzeilen: Vec<Kopfzeilen>,
    vollstaendig: bool,
    stand: Option<&Stand>,
    jetzt_ms: i64,
) -> Result<Angeglichen, Speicherfehler> {
    let geliefert = kopfzeilen.len();
    let mut entfernt = 0;
    if vollstaendig {
        let auf_dem_server: HashSet<&str> = kopfzeilen
            .iter()
            .map(|kopf| kopf.kennung.as_str())
            .collect();
        let fehlend: Vec<String> = speicher
            .server_kennungen(ordner_id)?
            .into_iter()
            .filter(|kennung| !auf_dem_server.contains(kennung.as_str()))
            .collect();
        entfernt = speicher.nachrichten_entfernen(ordner_id, &fehlend)?;
    }

    let eingeordnet = einordnen(speicher, konto_id, ordner_id, kopfzeilen, jetzt_ms)?;

    if let Some(stand) = stand {
        speicher.ordnerstand_merken(ordner_id, &als_ordnerstand(stand), jetzt_ms)?;
        speicher.vollstaendig_merken(ordner_id, vollstaendig)?;
    }

    Ok(Angeglichen {
        kopfzeilen: geliefert,
        flaggen: 0,
        entfernt,
        neu_ungelesen: eingeordnet.neu_ungelesen,
    })
}

/// Der kurze Weg: nur das, was sich seit dem gemerkten Stand getan hat.
///
/// Reihenfolge: erst entfernen, dann Flaggen, dann Neues. Eine Kennung, die
/// verschwunden UND neu ist, gibt es nicht (UIDs werden nicht wiederverwendet,
/// JMAP-Ids auch nicht) — aber falls ein Server es doch tut, gewinnt das
/// Neue, weil es zuletzt geschrieben wird.
pub fn aenderungen_anwenden(
    speicher: &mut Speicher,
    konto_id: &str,
    ordner_id: &str,
    aenderungen: Aenderungen,
    jetzt_ms: i64,
) -> Result<Angeglichen, Speicherfehler> {
    let entfernt = speicher.nachrichten_entfernen(ordner_id, &aenderungen.entfernt)?;

    let staende: Vec<Flaggenstand> = aenderungen
        .flaggen
        .iter()
        .map(|(kennung, flaggen)| Flaggenstand {
            server_kennung: kennung.clone(),
            flaggen: flaggen_als_text(flaggen),
            gelesen: flaggen.contains(&Flagge::Gelesen),
            markiert: flaggen.contains(&Flagge::Markiert),
        })
        .collect();
    let flaggen = speicher.flaggen_angleichen(ordner_id, &staende)?;

    let geliefert = aenderungen.kopfzeilen.len();
    let mut neu_ungelesen = Vec::new();
    if geliefert > 0 {
        neu_ungelesen = einordnen(
            speicher,
            konto_id,
            ordner_id,
            aenderungen.kopfzeilen,
            jetzt_ms,
        )?
        .neu_ungelesen;
    }

    speicher.ordnerstand_merken(ordner_id, &als_ordnerstand(&aenderungen.stand), jetzt_ms)?;

    Ok(Angeglichen {
        kopfzeilen: geliefert,
        flaggen,
        entfernt,
        neu_ungelesen,
    })
}

pub fn als_ordnerstand(stand: &Stand) -> Ordnerstand {
    Ordnerstand {
        uidvalidity: stand.uidvalidity,
        uidnext: stand.uidnext,
        anzahl: stand.anzahl,
        highestmodseq: stand.highestmodseq,
        zustand: stand.zustand.clone(),
    }
}

pub fn als_stand(stand: &Ordnerstand) -> Stand {
    Stand {
        uidvalidity: stand.uidvalidity,
        uidnext: stand.uidnext,
        anzahl: stand.anzahl,
        highestmodseq: stand.highestmodseq,
        zustand: stand.zustand.clone(),
    }
}

/// Ob ein gemerkter Stand überhaupt einen Änderungsweg trägt. Ohne UIDNEXT
/// (IMAP) und ohne `state` (JMAP) gibt es nichts, wogegen sich fragen liesse.
pub fn stand_traegt(stand: &Ordnerstand) -> bool {
    stand.uidnext.is_some() || stand.zustand.is_some()
}

fn flaggen_als_text(flaggen: &[Flagge]) -> String {
    flaggen
        .iter()
        .map(flagge_als_text)
        .collect::<Vec<_>>()
        .join(",")
}

fn flagge_als_text(flagge: &Flagge) -> String {
    match flagge {
        Flagge::Gelesen => "gelesen".to_owned(),
        Flagge::Markiert => "markiert".to_owned(),
        Flagge::Beantwortet => "beantwortet".to_owned(),
        Flagge::Weitergeleitet => "weitergeleitet".to_owned(),
        Flagge::Entwurf => "entwurf".to_owned(),
        Flagge::Geloescht => "geloescht".to_owned(),
        Flagge::Eigen(name) => name.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_store::KontoZeile;

    const ORDNER: &str = "k1/INBOX";
    const JETZT: i64 = 1_765_706_400_000;

    fn speicher() -> Speicher {
        let speicher = Speicher::fluechtig().expect("Datenbank");
        speicher
            .konto_schreiben(&KontoZeile {
                id: "k1".into(),
                beschriftung: "Test".into(),
                adresse: "test@beispiel.de".into(),
                protokoll: "imap".into(),
                zugang_json: None,
                tresor_kennung: None,
                zuletzt_geprueft_am: None,
                gesundheit: None,
                absendername: None,
            })
            .expect("Konto");
        speicher
            .ordner_sichern(ORDNER, "k1", "INBOX", '/')
            .expect("Ordner");
        speicher
    }

    fn kopf(kennung: &str, flaggen: Vec<Flagge>) -> Kopfzeilen {
        Kopfzeilen {
            kennung: kennung.into(),
            message_id: Some(format!("<{kennung}@beispiel.de>")),
            in_reply_to: None,
            references: Vec::new(),
            betreff: format!("Nachricht {kennung}"),
            von_name: Some("Lena Sommer".into()),
            von: "a@beispiel.de".into(),
            an: vec![mail_proto::Anschrift {
                name: Some("Eva Klein".into()),
                adresse: "eva@beispiel.de".into(),
            }],
            kopie: Vec::new(),
            gesendet_am: JETZT,
            groesse: 100,
            flaggen,
        }
    }

    fn imap_stand(uidnext: u32, anzahl: u32) -> Stand {
        Stand {
            uidvalidity: Some(7),
            uidnext: Some(uidnext),
            anzahl: Some(anzahl),
            highestmodseq: None,
            zustand: None,
        }
    }

    /// (Kennung, gelesen, markiert), nach Kennung sortiert.
    fn bestand(speicher: &Speicher) -> Vec<(String, bool, bool)> {
        let mut befehl = speicher
            .verbindung()
            .prepare(
                "SELECT server_kennung, gelesen, markiert FROM nachrichten
                 WHERE ordner_id = ?1 ORDER BY CAST(server_kennung AS INTEGER)",
            )
            .expect("Abfrage");
        befehl
            .query_map([ORDNER], |z| Ok((z.get(0)?, z.get(1)?, z.get(2)?)))
            .expect("Zeilen")
            .collect::<Result<_, _>>()
            .expect("Zeilen")
    }

    /// Ein Ordner mit 1, 2, 3 — so, wie ihn der erste volle Abgleich legt.
    fn eingelesen() -> Speicher {
        let mut speicher = speicher();
        assert_eq!(
            uidvalidity_pruefen(&speicher, ORDNER, 7).expect("prüfen"),
            None
        );
        seite_anwenden(
            &mut speicher,
            "k1",
            ORDNER,
            vec![kopf("3", vec![]), kopf("2", vec![]), kopf("1", vec![])],
            true,
            Some(&imap_stand(4, 3)),
            JETZT,
        )
        .expect("einlesen");
        speicher
    }

    #[test]
    fn der_abgleich_legt_den_namen_des_absenders_ab() {
        let speicher = eingelesen();
        let gespraech = &speicher.threads(ORDNER, None, 1).expect("Liste")[0].thread_schluessel;
        let absender = speicher
            .fremde_absender("k1", Some(ORDNER), gespraech, "test@beispiel.de")
            .expect("lesen")
            .remove(0);
        assert_eq!(absender.name.as_deref(), Some("Lena Sommer"));
        assert_eq!(absender.adresse, "a@beispiel.de");
        let an = speicher
            .empfaenger_der_neuesten(ORDNER, gespraech)
            .expect("lesen");
        assert_eq!(
            an.empfaenger.as_deref(),
            Some(r#"[[["Eva Klein","eva@beispiel.de"]],[]]"#)
        );
    }

    #[test]
    fn ohne_stand_traegt_kein_aenderungsweg_und_der_volle_merkt_ihn_sich() {
        let speicher = speicher();
        let stand = speicher
            .ordnerstand(ORDNER)
            .expect("lesen")
            .expect("Ordner");
        assert!(
            !stand_traegt(&stand),
            "ein frischer Ordner hat keinen Stand"
        );

        let speicher = eingelesen();
        let stand = speicher
            .ordnerstand(ORDNER)
            .expect("lesen")
            .expect("Ordner");
        assert!(stand_traegt(&stand));
        assert_eq!(stand.uidnext, Some(4));
        assert_eq!(stand.anzahl, Some(3));
        assert_eq!(stand.uidvalidity, Some(7));
        assert_eq!(bestand(&speicher).len(), 3);
    }

    #[test]
    fn neue_nachricht_kommt_dazu_und_der_stand_rueckt_vor() {
        let mut speicher = eingelesen();
        let ergebnis = aenderungen_anwenden(
            &mut speicher,
            "k1",
            ORDNER,
            Aenderungen {
                kopfzeilen: vec![kopf("4", vec![])],
                stand: imap_stand(5, 4),
                ..Aenderungen::default()
            },
            JETZT,
        )
        .expect("anwenden");

        let thread_id = ergebnis
            .neu_ungelesen
            .first()
            .map(|neu| neu.thread_id.clone())
            .unwrap_or_default();
        assert_eq!(
            ergebnis,
            Angeglichen {
                kopfzeilen: 1,
                flaggen: 0,
                entfernt: 0,
                neu_ungelesen: vec![NeueNachricht {
                    nachricht_id: format!("{ORDNER}/4"),
                    thread_id,
                    von: "a@beispiel.de".into(),
                    betreff: "Nachricht 4".into(),
                    gesendet_am: JETZT,
                }],
            }
        );
        assert_eq!(bestand(&speicher).len(), 4);
        let stand = speicher
            .ordnerstand(ORDNER)
            .expect("lesen")
            .expect("Ordner");
        assert_eq!(stand.uidnext, Some(5));
        assert_eq!(stand.anzahl, Some(4));
    }

    #[test]
    fn geaenderte_flaggen_werden_uebernommen_und_unveraenderte_nicht_gezaehlt() {
        let mut speicher = eingelesen();
        let ergebnis = aenderungen_anwenden(
            &mut speicher,
            "k1",
            ORDNER,
            Aenderungen {
                flaggen: vec![
                    ("1".into(), vec![]),
                    ("2".into(), vec![Flagge::Gelesen, Flagge::Markiert]),
                    ("3".into(), vec![]),
                ],
                stand: imap_stand(4, 3),
                ..Aenderungen::default()
            },
            JETZT,
        )
        .expect("anwenden");

        assert_eq!(ergebnis.flaggen, 1, "nur Nummer 2 hat sich geändert");
        assert_eq!(ergebnis.kopfzeilen, 0, "Flaggen kosten keine Kopfzeilen");
        assert_eq!(
            bestand(&speicher),
            vec![
                ("1".into(), false, false),
                ("2".into(), true, true),
                ("3".into(), false, false)
            ]
        );
        let flaggen: String = speicher
            .verbindung()
            .query_row(
                "SELECT flaggen FROM nachrichten WHERE id = 'k1/INBOX/2'",
                [],
                |z| z.get(0),
            )
            .expect("Flaggen");
        assert_eq!(flaggen, "gelesen,markiert");
    }

    #[test]
    fn geloeschte_nachricht_verschwindet_lokal_und_fremde_kennungen_schaden_nicht() {
        let mut speicher = eingelesen();
        let ergebnis = aenderungen_anwenden(
            &mut speicher,
            "k1",
            ORDNER,
            Aenderungen {
                // „99" gab es hier nie — bei JMAP meldet `Email/changes` das
                // ganze Konto, nicht nur diesen Ordner.
                entfernt: vec!["2".into(), "99".into()],
                stand: imap_stand(4, 2),
                ..Aenderungen::default()
            },
            JETZT,
        )
        .expect("anwenden");

        assert_eq!(ergebnis.entfernt, 1);
        assert_eq!(
            bestand(&speicher),
            vec![("1".into(), false, false), ("3".into(), false, false)]
        );
    }

    #[test]
    fn geaenderte_uidvalidity_verwirft_nachrichten_und_stand() {
        let speicher = eingelesen();
        let verworfen = uidvalidity_pruefen(&speicher, ORDNER, 8).expect("prüfen");
        assert_eq!(verworfen, Some((7, 3)));

        assert!(bestand(&speicher).is_empty());
        let stand = speicher
            .ordnerstand(ORDNER)
            .expect("lesen")
            .expect("Ordner");
        assert_eq!(stand.uidvalidity, Some(8));
        // Ein UIDNEXT aus dem alten Ordner liesse den Änderungsweg alles
        // darunter überspringen.
        assert!(!stand_traegt(&stand), "der alte Stand überlebt: {stand:?}");
    }

    #[test]
    fn volle_seite_raeumt_auf_teilseite_nicht() {
        // Teilseite: Was fehlt, liegt vielleicht nur weiter hinten.
        let mut speicher = eingelesen();
        let ergebnis = seite_anwenden(
            &mut speicher,
            "k1",
            ORDNER,
            vec![kopf("3", vec![])],
            false,
            Some(&imap_stand(4, 3)),
            JETZT,
        )
        .expect("Teilseite");
        assert_eq!(ergebnis.entfernt, 0);
        assert_eq!(bestand(&speicher).len(), 3);

        // Vollständig: Was fehlt, gibt es beim Server nicht mehr.
        let ergebnis = seite_anwenden(
            &mut speicher,
            "k1",
            ORDNER,
            vec![kopf("3", vec![])],
            true,
            Some(&imap_stand(4, 1)),
            JETZT,
        )
        .expect("volle Seite");
        assert_eq!(ergebnis.entfernt, 2);
        assert_eq!(bestand(&speicher), vec![("3".into(), false, false)]);
    }

    /// JMAP liefert geänderte Nachrichten mit ihren Kopfzeilen mit. Die sind
    /// nicht neu — sonst klingelte es bei jedem „gelesen“ vom Telefon.
    #[test]
    fn mitgelieferte_bekannte_nachricht_ist_nicht_neu() {
        let mut speicher = eingelesen();
        let ergebnis = aenderungen_anwenden(
            &mut speicher,
            "k1",
            ORDNER,
            Aenderungen {
                // 2 ist bekannt und kommt (ungelesen) noch einmal mit.
                kopfzeilen: vec![kopf("2", vec![]), kopf("4", vec![])],
                stand: imap_stand(5, 4),
                ..Aenderungen::default()
            },
            JETZT,
        )
        .expect("anwenden");

        let neu: Vec<&str> = ergebnis
            .neu_ungelesen
            .iter()
            .map(|neu| neu.nachricht_id.as_str())
            .collect();
        assert_eq!(neu, [format!("{ORDNER}/4")]);
    }

    /// Neu, aber schon gelesen (am Telefon, bevor dieser Abgleich lief) oder
    /// ein Entwurf: nichts, wofür es klingeln sollte.
    #[test]
    fn neu_aber_gelesen_oder_entwurf_zaehlt_nicht() {
        let mut speicher = eingelesen();
        let ergebnis = aenderungen_anwenden(
            &mut speicher,
            "k1",
            ORDNER,
            Aenderungen {
                kopfzeilen: vec![
                    kopf("4", vec![Flagge::Gelesen]),
                    kopf("5", vec![Flagge::Entwurf]),
                    kopf("6", vec![Flagge::Markiert]),
                ],
                stand: imap_stand(7, 6),
                ..Aenderungen::default()
            },
            JETZT,
        )
        .expect("anwenden");

        let neu: Vec<&str> = ergebnis
            .neu_ungelesen
            .iter()
            .map(|neu| neu.nachricht_id.as_str())
            .collect();
        assert_eq!(neu, [format!("{ORDNER}/6")]);
        assert_eq!(bestand(&speicher).len(), 6, "geschrieben wird trotzdem alles");
    }
}
