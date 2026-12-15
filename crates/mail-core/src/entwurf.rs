//! Entwürfe: Wer schreibt, verliert nichts.
//!
//! Die maßgebliche Fassung liegt in der Datenbank dieses Geräts.
//! `entwurf_speichern` schreibt sie sofort und ohne Netz — nach jeder Pause
//! im Tippen, beim Schließen. Beim Server liegt eine Kopie im Ordner
//! „Entwürfe", damit andere Geräte und Programme ihn sehen; die überträgt
//! `entwuerfe_abgleichen`, und jeder Abgleich holt nach, was liegen blieb.
//!
//! **Ersetzen heisst: erst die neue Fassung einlegen, dann die alte
//! löschen.** IMAP kann eine Nachricht nicht ändern. Bricht es dazwischen
//! ab, liegen kurz zwei da — in der anderen Reihenfolge läge keine da.
//!
//! **Gelöscht wird nur, was beweisbar die eigene Kopie ist:** über UID und
//! UIDVALIDITY oder über eine Message-Id, die dieses Gerät für genau diese
//! Fassung vergeben hat.
//!
//! Was ein Entwurf von der beantworteten Mail braucht (Bezug, Kette,
//! weitergeleitete Anhänge), übernimmt er beim ersten Speichern. Wer eine
//! Woche später weiterschreibt, hat das Original vielleicht längst
//! archiviert — und damit hat es eine andere Kennung.

use mail_parser::MessageParser;
use mail_proto::{Flagge, Fundort, Kontobackend, Protokollfehler};
use mail_store::{
    Entwurfsdateiinhalt, Entwurfsfelder, Entwurfskopf, Entwurfskopie, Entwurfszeile, Gespeichert,
};

use crate::ansicht::{AnhangAnsicht, ThreadZeile};
use crate::fehler::{Ergebnis, Fehler};
use crate::kern::{Kern, jetzt_ms, kennung_zerlegen, ordner_mit_rolle, speicherfehler, zerlege};
use crate::koerper;
use crate::schreiben::{self, Beilage, Datei, Schreibart};

/// So steht ein eigener Entwurf in der Liste (`ThreadZeile::thread_id`).
/// Nachrichten- und Gesprächskennungen beginnen nie so.
pub(crate) const EIGENER: &str = "entwurf:";

/// Die Vorschau eines Entwurfs, dessen Versand abbrach.
pub const VERSAND_UNKLAR: &str = "Vielleicht schon gesendet — beim Senden abgebrochen";

/// So lange bleibt die leere Zeile eines gesendeten oder verworfenen
/// Entwurfs stehen (siehe `006_entwuerfe.sql`).
pub(crate) const RIEGEL_BLEIBT_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// Ab so viel Anhang bekommt die Übertragung eine eigene Verbindung. Auf der
/// gemerkten liefe bei IMAP sonst jedes Öffnen einer Mail dahinter an.
const EIGENE_VERBINDUNG_AB: u64 = 1024 * 1024;

/// Was in der Schreibmaske steht, ohne die Anhänge. Die Empfängerfelder
/// kommen als Text, so wie sie dastehen — ein Entwurf darf halb fertig sein.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Entwurfsinhalt {
    pub konto_id: String,
    pub art: Schreibart,
    pub bezug_nachricht_id: Option<String>,
    pub an: String,
    pub kopie: String,
    pub blindkopie: String,
    pub betreff: String,
    pub text: String,
    /// Die HTML-Signatur des Kontos geht mit. Sie steht nicht in `text`,
    /// sondern wird beim Bauen über dem Zitat eingesetzt. Vorbelegt aus
    /// `Schreibvorlage::html_signatur`; die Maske kann sie je Mail abschalten.
    /// Bei einer Klartext-Signatur `false` — die steht im Text.
    pub mit_signatur: bool,
}

/// Ein Entwurf zum Weiterschreiben.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Entwurf {
    pub id: String,
    /// Die nächste Speicherung muss eine höhere Zahl mitgeben.
    pub stand: i64,
    pub inhalt: Entwurfsinhalt,
    pub anhaenge: Vec<AnhangAnsicht>,
    /// Er kam mit Formatierung aus einem anderen Programm. Hier gibt es nur
    /// reinen Text; ab der ersten Änderung ist die Formatierung auch beim
    /// Server weg. Die Oberfläche soll das sagen.
    pub verliert_formatierung: bool,
    /// Ein früherer Versand brach ab (die App starb dabei), und ob die Mail
    /// draussen ist, steht nicht fest: Zeitpunkt des Versuchs. Die
    /// Oberfläche fragt die Person und ruft `entwurf_versand_klaeren`.
    pub versand_unklar_seit: Option<i64>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Setzt die Signatur eines Kontos (Klartext). Leer oder `None`: keine.
    pub async fn signatur_setzen(
        &self,
        konto_id: String,
        signatur: Option<String>,
    ) -> Ergebnis<()> {
        let signatur = signatur
            .map(|text| text.replace("\r\n", "\n").trim_end().to_owned())
            .filter(|text| !text.trim().is_empty());
        let da = self
            .speicher()?
            .signatur_schreiben(&konto_id, signatur.as_deref())
            .map_err(speicherfehler)?;
        if !da {
            return Err(Fehler::NichtGefunden {
                was: format!("Konto {konto_id}"),
            });
        }
        Ok(())
    }

    /// Speichert den Entwurf auf diesem Gerät. Ohne Netz.
    ///
    /// `stand` zählt die Oberfläche bei jedem Aufruf hoch: Überholen sich
    /// zwei Speicherungen, gilt die höhere Zahl. Ist der Entwurf schon
    /// gesendet oder verworfen, geschieht nichts. Gibt seine Anhänge zurück —
    /// beim ersten Mal einer Weiterleitung sind das die des Originals.
    pub async fn entwurf_speichern(
        &self,
        entwurf_id: String,
        stand: i64,
        inhalt: Entwurfsinhalt,
    ) -> Ergebnis<Vec<AnhangAnsicht>> {
        let gespeichert = self
            .speicher()?
            .entwurf_schreiben(
                &Entwurfskopf {
                    id: &entwurf_id,
                    konto_id: &inhalt.konto_id,
                    art: art_als_text(inhalt.art),
                    bezug_nachricht_id: inhalt
                        .bezug_nachricht_id
                        .as_deref()
                        .filter(|_| inhalt.art != Schreibart::Neu),
                },
                &Entwurfsfelder {
                    an: inhalt.an,
                    kopie: inhalt.kopie,
                    blindkopie: inhalt.blindkopie,
                    betreff: inhalt.betreff,
                    text: inhalt.text,
                    mit_signatur: inhalt.mit_signatur,
                },
                stand,
                jetzt_ms(),
            )
            .map_err(speicherfehler)?;
        // Der Text ist sicher. Fehlt das Original, bleibt der Bezug offen;
        // spätestens beim Senden wird er noch einmal verlangt. Hier ohne
        // Netz: Die Oberfläche wartet beim Schliessen auf diesen Aufruf.
        if gespeichert == Gespeichert::Neu
            && let Err(fehler) = self.bezug_uebernehmen(&entwurf_id, false).await
        {
            tracing::warn!(%entwurf_id, %fehler, "Bezug des Entwurfs nicht übernommen");
        }
        self.entwurf_anhaenge(&entwurf_id)
    }

    /// Hängt Dateien an einen gespeicherten Entwurf und gibt alle Anhänge
    /// zurück. Über der Grenze wird nichts angehängt.
    pub async fn entwurf_anhaengen(
        &self,
        entwurf_id: String,
        dateien: Vec<Datei>,
    ) -> Ergebnis<Vec<AnhangAnsicht>> {
        let mut beilagen = schreiben::beilagen_aus_dateien(dateien);
        let neue = beilagen.len();
        let mut speicher = self.speicher()?;
        beilagen.extend(als_beilagen(
            speicher
                .entwurf_dateiinhalte(&entwurf_id)
                .map_err(speicherfehler)?,
        ));
        schreiben::groesse_pruefen(&beilagen)?;
        beilagen.truncate(neue);
        let da = speicher
            .entwurf_dateien_dazu(&entwurf_id, &als_dateien(beilagen), jetzt_ms())
            .map_err(speicherfehler)?;
        drop(speicher);
        if !da {
            return Err(nicht_da(&entwurf_id));
        }
        self.entwurf_anhaenge(&entwurf_id)
    }

    pub async fn entwurf_anhang_entfernen(
        &self,
        entwurf_id: String,
        anhang_id: String,
    ) -> Ergebnis<Vec<AnhangAnsicht>> {
        self.speicher()?
            .entwurf_datei_entfernen(&entwurf_id, &anhang_id, jetzt_ms())
            .map_err(speicherfehler)?;
        self.entwurf_anhaenge(&entwurf_id)
    }

    /// Die Liste für den Ordner „Entwürfe", neueste zuerst. Ohne Netz.
    ///
    /// Eine Zeile je Entwurf und nicht je Gespräch: Zwei Antworten auf
    /// dieselbe Mail sind zwei Entwürfe. `thread_id` ist hier der Schlüssel
    /// für `entwurf_oeffnen`, `beteiligte` sind die Empfänger. Entwürfe, die
    /// noch nicht beim Server sind, stehen mit darin.
    pub async fn entwuerfe(&self, ordner_id: String) -> Ergebnis<Vec<ThreadZeile>> {
        let (konto_id, _pfad) = zerlege(&ordner_id)?;
        let speicher = self.speicher()?;
        let zeile =
            |schluessel, betreff: String, beteiligte, am, hat_anhang, vorschau| ThreadZeile {
                thread_id: schluessel,
                betreff: if betreff.trim().is_empty() {
                    "(ohne Betreff)".to_owned()
                } else {
                    betreff
                },
                beteiligte,
                vorschau,
                letzte_nachricht_am: am,
                anzahl: 1,
                ungelesen: false,
                markiert: false,
                hat_anhang,
                schlummert_bis: None,
            };
        let mut zeilen: Vec<ThreadZeile> = speicher
            .entwuerfe_offene(&konto_id)
            .map_err(speicherfehler)?
            .into_iter()
            .map(|entwurf| {
                zeile(
                    format!("{EIGENER}{}", entwurf.id),
                    entwurf.felder.betreff,
                    vec![empfaenger_kurz(&entwurf.felder.an)],
                    entwurf.geaendert_am,
                    entwurf.hat_anhang,
                    if entwurf.versand.is_some() {
                        VERSAND_UNKLAR.to_owned()
                    } else {
                        String::new()
                    },
                )
            })
            .collect();
        for fremd in speicher
            .serverentwuerfe(&ordner_id)
            .map_err(speicherfehler)?
        {
            // Die Empfänger stehen nur in der Rohfassung. Bis sie geholt ist,
            // bleibt die Zeile ohne — der Absender ist man selbst.
            let an = speicher
                .rohfassung(&fremd.nachricht_id)
                .map_err(speicherfehler)?
                .and_then(|(_, roh)| roh)
                .and_then(|roh| schreiben::beteiligte(&roh))
                .map(|(_, an, _)| empfaenger_kurz(&schreiben::adressen_als_feld(&an)));
            zeilen.push(zeile(
                fremd.nachricht_id,
                fremd.betreff,
                an.into_iter().collect(),
                fremd.gesendet_am,
                fremd.hat_anhang,
                String::new(),
            ));
        }
        zeilen.sort_by_key(|zeile| std::cmp::Reverse(zeile.letzte_nachricht_am));
        Ok(zeilen)
    }

    /// Öffnet einen Entwurf zum Weiterschreiben.
    ///
    /// `schluessel` ist die `thread_id` aus `entwuerfe` — oder die eines
    /// Suchtreffers in diesem Ordner. Einer von einem anderen Gerät wird
    /// dabei zu einem eigenen; beim Server ändert das nichts, solange
    /// niemand etwas ändert.
    pub async fn entwurf_oeffnen(
        &self,
        ordner_id: String,
        schluessel: String,
    ) -> Ergebnis<Entwurf> {
        if let Some(id) = schluessel.strip_prefix(EIGENER) {
            return self.entwurf_ansicht(id, false);
        }
        let (konto_id, pfad) = zerlege(&ordner_id)?;
        let nachricht_id = {
            let speicher = self.speicher()?;
            if speicher
                .rohfassung(&schluessel)
                .map_err(speicherfehler)?
                .is_some()
            {
                schluessel
            } else {
                speicher
                    .nachrichten_im_thread(&ordner_id, &schluessel)
                    .map_err(speicherfehler)?
                    .pop()
                    .map(|nachricht| nachricht.id)
                    .ok_or_else(|| nicht_da(&schluessel))?
            }
        };
        let (nachricht_ordner, kennung) = kennung_zerlegen(&nachricht_id)?;
        if nachricht_ordner != ordner_id {
            return Err(nicht_da(&nachricht_id));
        }
        let eigener = self
            .speicher()?
            .entwurf_zu_kopie(&ordner_id, &kennung)
            .map_err(speicherfehler)?;
        if let Some(id) = eigener {
            return self.entwurf_ansicht(&id, false);
        }

        let fehlt = self
            .speicher()?
            .rohfassung(&nachricht_id)
            .map_err(speicherfehler)?
            .is_none_or(|(_, roh)| roh.is_none());
        if fehlt {
            let backend = self.backend(&konto_id)?;
            self.koerper_holen(
                backend.as_ref(),
                &pfad,
                vec![(nachricht_id.clone(), kennung.clone())],
            )
            .await?;
        }
        let roh = self.rohfassung_lesen(&konto_id, &nachricht_id).await?;
        let gelesen = entwurf_lesen(&roh).ok_or_else(|| Fehler::Speicher {
            grund: format!("Entwurf {nachricht_id} ist nicht zerlegbar"),
        })?;

        let id = uuid::Uuid::new_v4().to_string();
        let mut speicher = self.speicher()?;
        // Ein zweiter Klick, während der Text noch unterwegs war.
        let schon = speicher
            .entwurf_zu_kopie(&ordner_id, &kennung)
            .map_err(speicherfehler)?;
        let id = match schon {
            Some(schon) => schon,
            None => {
                speicher
                    .entwurf_uebernehmen(
                        &Entwurfskopf {
                            id: &id,
                            konto_id: &konto_id,
                            art: art_als_text(gelesen.art),
                            bezug_nachricht_id: None,
                        },
                        &gelesen.felder,
                        gelesen.antwort_auf.as_deref(),
                        &kette_schreiben(&gelesen.kette),
                        &als_dateien(gelesen.beilagen),
                        &ordner_id,
                        &kennung,
                        gelesen.gesendet_am,
                    )
                    .map_err(speicherfehler)?;
                id
            }
        };
        drop(speicher);
        self.entwurf_ansicht(&id, gelesen.formatiert)
    }

    /// Verwirft einen Entwurf, auch einen nie gespeicherten. Hier ist er
    /// sofort weg, beim Server nach dem nächsten `entwuerfe_abgleichen`.
    pub async fn entwurf_verwerfen(&self, entwurf_id: String) -> Ergebnis<()> {
        self.speicher()?
            .entwurf_beenden(&entwurf_id, jetzt_ms())
            .map_err(speicherfehler)
    }

    /// Bringt die Entwürfe eines Kontos zum Server: neue Fassungen ablegen,
    /// überholte löschen. Jeder `abgleichen` tut das mit; eigens zu rufen
    /// nach längerer Pause im Schreiben, beim Schließen, nach dem Senden und
    /// nach dem Verwerfen.
    pub async fn entwuerfe_abgleichen(&self, konto_id: String) -> Ergebnis<()> {
        self.entwuerfe_uebertragen(&konto_id, true).await
    }
}

impl Kern {
    /// `warten: false` gibt auf, wenn schon eine Übertragung läuft: Ein
    /// Abgleich soll nicht hinter 25 MB Anhang stehen.
    pub(crate) async fn entwuerfe_uebertragen(&self, konto_id: &str, warten: bool) -> Ergebnis<()> {
        let sperre = self.abgleich_sperre(&format!("{EIGENER}{konto_id}"))?;
        let _gesperrt = if warten {
            sperre.lock().await
        } else {
            match sperre.try_lock() {
                Ok(gesperrt) => gesperrt,
                Err(_) => return Ok(()),
            }
        };
        let mut erster_fehler = None;
        if let Err(fehler) = self.abgebrochene_versuche_melden(konto_id).await {
            tracing::warn!(%fehler, "abgebrochene Sendeversuche nicht geprüft");
            erster_fehler = Some(fehler);
        }
        let hochzuladen = self
            .speicher()?
            .entwuerfe_hochzuladende(konto_id)
            .map_err(speicherfehler)?;

        if !hochzuladen.is_empty() {
            let backend = self.backend(konto_id)?;
            let ordner = backend.ordner().await?;
            let pfad = match ordner_mit_rolle(&ordner, "drafts") {
                Some(pfad) => pfad,
                None => {
                    let pfad = backend.entwuerfe_ordner_anlegen().await?;
                    tracing::info!(%pfad, "Entwürfe-Ordner angelegt");
                    pfad
                }
            };
            for id in hochzuladen {
                if let Err(fehler) = self
                    .entwurf_hochladen(backend.as_ref(), konto_id, &pfad, &id)
                    .await
                {
                    tracing::warn!(entwurf = %id, %fehler, "Entwurf nicht abgelegt");
                    erster_fehler.get_or_insert(fehler);
                }
            }
        }

        // Erst hier lesen: Das Hochladen hat gerade welche überholt.
        let ueberholte = self
            .speicher()?
            .entwurf_kopien_ueberholte(konto_id)
            .map_err(speicherfehler)?;
        if !ueberholte.is_empty() {
            let backend = self.backend(konto_id)?;
            for kopie in ueberholte {
                let (_konto, pfad) = zerlege(&kopie.ordner_id)?;
                let geloescht = kopie_loeschen(backend.as_ref(), &pfad, &kopie).await;
                let mut speicher = self.speicher()?;
                match geloescht {
                    Ok(()) => speicher
                        .entwurf_kopie_weg(kopie.id)
                        .map_err(speicherfehler)?,
                    Err(fehler) => {
                        tracing::warn!(kopie = kopie.id, %fehler, "Alte Fassung nicht gelöscht");
                        // Ohne Verbindung ist es kein Fehlversuch: Wer einen
                        // Tag offline ist, soll danach keine Reste behalten.
                        if !matches!(fehler, Protokollfehler::NichtErreichbar(_)) {
                            speicher
                                .entwurf_kopie_gescheitert(kopie.id)
                                .map_err(speicherfehler)?;
                        }
                        erster_fehler.get_or_insert(fehler.into());
                    }
                }
            }
        }
        erster_fehler.map_or(Ok(()), Err)
    }

    async fn entwurf_hochladen(
        &self,
        gemerktes: &dyn Kontobackend,
        konto_id: &str,
        pfad: &str,
        id: &str,
    ) -> Ergebnis<()> {
        if let Err(fehler) = self.bezug_uebernehmen(id, true).await {
            tracing::debug!(entwurf = id, %fehler, "Bezug weiter offen");
        }
        // Zeile und Dateien unter EINER Sperre: Sie gehören zur selben
        // Fassung, und deren Nummer wird danach als hochgeladen gemerkt.
        let (entwurf, beilagen) = {
            let speicher = self.speicher()?;
            let Some(entwurf) = speicher
                .entwurf(id)
                .map_err(speicherfehler)?
                .filter(|entwurf| entwurf.zustand == "offen")
            else {
                return Ok(());
            };
            let dateien = speicher.entwurf_dateiinhalte(id).map_err(speicherfehler)?;
            (entwurf, als_beilagen(dateien))
        };
        let konto = self.konto_zeile(konto_id)?;
        let signatur = self.signaturteil(konto_id, entwurf.felder.mit_signatur)?;
        let jetzt = jetzt_ms();
        let message_id = format!("entwurf.{id}.{}@rustymail", uuid::Uuid::new_v4().simple());
        let kette = kette_lesen(&entwurf.kette_json);
        let roh = schreiben::bauen_mit_kennung(
            &schreiben::Ausgang {
                von_name: konto.absendername.as_deref(),
                von_adresse: &konto.adresse,
                an: &schreiben::adressen_soweit_gueltig(&entwurf.felder.an),
                kopie: &schreiben::adressen_soweit_gueltig(&entwurf.felder.kopie),
                blindkopie: &schreiben::adressen_soweit_gueltig(&entwurf.felder.blindkopie),
                betreff: &entwurf.felder.betreff,
                text: &entwurf.felder.text,
                bezug: entwurf.antwort_auf.as_deref(),
                references: &kette,
                beilagen: &beilagen,
                gesendet_am: entwurf.geaendert_am,
                // Dieselbe Form wie beim Versand: Wer den Entwurf in einem
                // anderen Programm öffnet, sieht die Signatur mit Logo.
                signatur: signatur.as_ref(),
            },
            // Die Blindkopie gehört in den Entwurf: Er geht an niemanden,
            // und ohne sie fehlte sie auf dem anderen Gerät.
            true,
            &message_id,
        );

        let eigenes;
        let gross = beilagen.iter().map(|b| b.inhalt.len() as u64).sum::<u64>();
        let backend = if gross >= EIGENE_VERBINDUNG_AB {
            eigenes = self.backend_neu(konto_id)?;
            eigenes.as_ref()
        } else {
            gemerktes
        };
        let kopie = self
            .speicher()?
            .entwurf_kopie_vormerken(id, &format!("{konto_id}/{pfad}"), &message_id)
            .map_err(speicherfehler)?;
        let fundort = backend
            .anhaengen_und_finden(
                pfad,
                &roh,
                jetzt,
                &[Flagge::Entwurf, Flagge::Gelesen],
                &message_id,
            )
            .await?;
        self.speicher()?
            .entwurf_kopie_liegt(
                kopie,
                entwurf.aenderung,
                fundort.as_ref().map(|ort| ort.kennung.as_str()),
                fundort.as_ref().and_then(|ort| ort.uidvalidity),
            )
            .map_err(speicherfehler)?;
        tracing::info!(
            entwurf = id,
            fassung = entwurf.aenderung,
            "Entwurf abgelegt"
        );
        Ok(())
    }

    /// Holt aus der Bezugsnachricht, was der Entwurf zum Senden braucht.
    /// Ist das schon geschehen oder gibt es keinen Bezug, geschieht nichts.
    /// `netz: false` nimmt nur, was schon auf dem Gerät liegt.
    pub(crate) async fn bezug_uebernehmen(&self, id: &str, netz: bool) -> Ergebnis<()> {
        let entwurf = self.entwurf_zeile(id)?;
        let Some(nachricht_id) = entwurf
            .bezug_nachricht_id
            .as_deref()
            .filter(|_| entwurf.bezug_offen)
        else {
            return Ok(());
        };
        let liegt_hier = || -> Ergebnis<bool> {
            Ok(self
                .speicher()?
                .rohfassung(nachricht_id)
                .map_err(speicherfehler)?
                .is_some_and(|(_, roh)| roh.is_some()))
        };
        if !netz && !liegt_hier()? {
            return Ok(());
        }
        let (antwort_auf, kette, beilagen) = match art_aus_text(&entwurf.art) {
            Schreibart::Weiterleiten => {
                let roh = self
                    .rohfassung_lesen(&entwurf.konto_id, nachricht_id)
                    .await?;
                (None, Vec::new(), schreiben::beilagen(&roh))
            }
            _ => {
                let kopf = self.bezug_lesen(&entwurf.konto_id, nachricht_id).await?;
                (kopf.message_id, kopf.references, Vec::new())
            }
        };
        self.speicher()?
            .entwurf_bezug_schreiben(
                id,
                antwort_auf.as_deref(),
                &kette_schreiben(&kette),
                &als_dateien(beilagen),
            )
            .map_err(speicherfehler)
    }

    /// Ein Entwurf, der noch lebt. `verschwunden` zählt dazu: Seine Maske
    /// kann hier noch offen sein.
    pub(crate) fn entwurf_zeile(&self, id: &str) -> Ergebnis<Entwurfszeile> {
        self.speicher()?
            .entwurf(id)
            .map_err(speicherfehler)?
            .filter(|entwurf| entwurf.zustand != "beendet")
            .ok_or_else(|| nicht_da(id))
    }

    fn entwurf_anhaenge(&self, id: &str) -> Ergebnis<Vec<AnhangAnsicht>> {
        Ok(self
            .speicher()?
            .entwurf_dateien(id)
            .map_err(speicherfehler)?
            .into_iter()
            .map(|datei| AnhangAnsicht {
                id: datei.id,
                dateiname: datei.dateiname,
                medientyp: datei.medientyp,
                groesse: datei.groesse,
                inline: false,
                content_id: None,
            })
            .collect())
    }

    fn entwurf_ansicht(&self, id: &str, verliert_formatierung: bool) -> Ergebnis<Entwurf> {
        let entwurf = self.entwurf_zeile(id)?;
        Ok(Entwurf {
            id: entwurf.id,
            stand: entwurf.stand,
            inhalt: Entwurfsinhalt {
                konto_id: entwurf.konto_id,
                art: art_aus_text(&entwurf.art),
                bezug_nachricht_id: entwurf.bezug_nachricht_id,
                an: entwurf.felder.an,
                kopie: entwurf.felder.kopie,
                blindkopie: entwurf.felder.blindkopie,
                betreff: entwurf.felder.betreff,
                text: entwurf.felder.text,
                mit_signatur: entwurf.felder.mit_signatur,
            },
            anhaenge: self.entwurf_anhaenge(id)?,
            verliert_formatierung,
            versand_unklar_seit: entwurf.versand.map(|versand| versand.am),
        })
    }
}

async fn kopie_loeschen(
    backend: &dyn Kontobackend,
    pfad: &str,
    kopie: &Entwurfskopie,
) -> Result<(), Protokollfehler> {
    if let Some(kennung) = &kopie.kennung {
        let fundort = Fundort {
            kennung: kennung.clone(),
            uidvalidity: kopie.uidvalidity,
        };
        if backend.endgueltig_loeschen(pfad, &fundort).await? {
            return Ok(());
        }
    }
    // Wir wissen nicht (mehr), wo sie liegt. Eine eigene findet sich über
    // ihre Message-Id. Eine fremde bleibt liegen: lieber ein alter Entwurf
    // zu viel als eine gelöschte fremde Mail.
    if let Some(message_id) = &kopie.eigene_message_id {
        for fundort in backend.nach_message_id(pfad, message_id).await? {
            backend.endgueltig_loeschen(pfad, &fundort).await?;
        }
    }
    Ok(())
}

/// Was aus der Rohfassung eines fremden Entwurfs wird.
struct Gelesen {
    art: Schreibart,
    felder: Entwurfsfelder,
    antwort_auf: Option<String>,
    kette: Vec<String>,
    beilagen: Vec<Beilage>,
    gesendet_am: i64,
    formatiert: bool,
}

fn entwurf_lesen(roh: &[u8]) -> Option<Gelesen> {
    let nachricht = MessageParser::default().parse(roh)?;
    let kopf = schreiben::kopf_lesen(roh, "")?;
    let html = koerper::zerlegen(roh, "")?.html;
    // Die eigene HTML-Signatur macht einen Entwurf nicht zu einem
    // formatierten: Ihr HTML kommt beim nächsten Bauen wieder dazu, der
    // Rest ist Text. Ihre Textfassung fällt aus dem Text, sonst stünde sie
    // nach dem nächsten Speichern zweimal da.
    let mit_signatur = html
        .as_deref()
        .is_some_and(|html| html.contains(crate::signatur::MARKE));
    let formatiert = html.is_some() && !mit_signatur;
    let text = kopf.text.replace("\r\n", "\n");
    let text = if mit_signatur {
        crate::signatur::signatur_aus_text_nehmen(&text)
    } else {
        text
    };
    let antwort_auf = nachricht
        .in_reply_to()
        .and_then(|liste| liste.iter().next().map(|id| id.to_string()));
    Some(Gelesen {
        art: if antwort_auf.is_some() {
            Schreibart::Antworten
        } else {
            Schreibart::Neu
        },
        felder: Entwurfsfelder {
            an: schreiben::adressen_als_feld(&kopf.an),
            kopie: schreiben::adressen_als_feld(&kopf.kopie),
            blindkopie: schreiben::adressen_als_feld(&koerper::adressen(nachricht.bcc())),
            betreff: kopf.betreff,
            text,
            mit_signatur,
        },
        antwort_auf,
        kette: kopf.references,
        // Alle, auch eingebettete Bilder: Was hier fehlte, fehlte nach dem
        // ersten Speichern auch beim Server. Ausser den Bildern der eigenen
        // Signatur — die setzt das nächste Bauen wieder ein.
        beilagen: schreiben::alle_beilagen_ohne_signatur(roh),
        gesendet_am: if kopf.gesendet_am > 0 {
            kopf.gesendet_am
        } else {
            jetzt_ms()
        },
        formatiert,
    })
}

pub(crate) fn nicht_da(id: &str) -> Fehler {
    Fehler::NichtGefunden {
        was: format!("Entwurf {id}"),
    }
}

/// „Max Muster, Eva" statt der ganzen Adressen.
fn empfaenger_kurz(feld: &str) -> String {
    let namen: Vec<String> = schreiben::adressen_soweit_gueltig(feld)
        .into_iter()
        .map(|adresse| adresse.name.unwrap_or(adresse.adresse))
        .collect();
    if !namen.is_empty() {
        return format!("An: {}", namen.join(", "));
    }
    match feld.trim() {
        "" => "(ohne Empfänger)".to_owned(),
        halb_fertig => format!("An: {halb_fertig}"),
    }
}

fn als_dateien(beilagen: Vec<Beilage>) -> Vec<(String, Entwurfsdateiinhalt)> {
    beilagen
        .into_iter()
        .map(|beilage| {
            (
                uuid::Uuid::new_v4().to_string(),
                Entwurfsdateiinhalt {
                    dateiname: beilage.dateiname,
                    medientyp: beilage.medientyp,
                    inhalt: beilage.inhalt,
                },
            )
        })
        .collect()
}

pub(crate) fn als_beilagen(dateien: Vec<Entwurfsdateiinhalt>) -> Vec<Beilage> {
    dateien
        .into_iter()
        .map(|datei| Beilage {
            dateiname: datei.dateiname,
            medientyp: datei.medientyp,
            inhalt: datei.inhalt,
        })
        .collect()
}

fn kette_schreiben(kette: &[String]) -> String {
    serde_json::to_string(kette).unwrap_or_else(|_| "[]".to_owned())
}

pub(crate) fn kette_lesen(json: &str) -> Vec<String> {
    serde_json::from_str(json).unwrap_or_default()
}

fn art_als_text(art: Schreibart) -> &'static str {
    match art {
        Schreibart::Neu => "neu",
        Schreibart::Antworten => "antworten",
        Schreibart::AllenAntworten => "allen_antworten",
        Schreibart::Weiterleiten => "weiterleiten",
    }
}

fn art_aus_text(text: &str) -> Schreibart {
    match text {
        "antworten" => Schreibart::Antworten,
        "allen_antworten" => Schreibart::AllenAntworten,
        "weiterleiten" => Schreibart::Weiterleiten,
        _ => Schreibart::Neu,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Anmeldeart, Einrichtung, Ereignis, EreignisHoerer, Kontoentwurf, Protokoll, Tresor,
        Verbindungsdaten, Verschluesselung,
    };
    use std::sync::Arc;

    struct Attrappe;

    impl Tresor for Attrappe {
        fn lies(&self, _kennung: String) -> Ergebnis<Option<String>> {
            Ok(Some("geheim".into()))
        }
        fn schreib(&self, _kennung: String, _geheimnis: String) -> Ergebnis<()> {
            Ok(())
        }
        fn loesche(&self, _kennung: String) -> Ergebnis<()> {
            Ok(())
        }
    }

    impl EreignisHoerer for Attrappe {
        fn hoere(&self, _ereignis: Ereignis) {}
    }

    fn kern_in(verzeichnis: &std::path::Path) -> Arc<Kern> {
        Kern::neu(
            Einrichtung {
                datenverzeichnis: verzeichnis.to_string_lossy().into_owned(),
            },
            Arc::new(Attrappe),
            Arc::new(Attrappe),
        )
        .expect("Kern")
    }

    async fn konto(kern: &Kern) -> String {
        kern.konto_anlegen(Kontoentwurf {
            beschriftung: "Test".into(),
            adresse: "ich@beispiel.de".into(),
            absendername: None,
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                // Antwortet niemand: Diese Tests laufen ohne Netz.
                host: "127.0.0.1".into(),
                port: 1,
                benutzer: "ich".into(),
                verschluesselung: Verschluesselung::Tls,
                jmap_sitzung: None,
                anmeldeart: Anmeldeart::Passwort,
                anbieter: None,
                smtp_host: None,
                smtp_port: None,
            },
            geheimnis: "geheim".into(),
        })
        .await
        .expect("Konto")
    }

    fn inhalt(konto_id: &str, text: &str) -> Entwurfsinhalt {
        Entwurfsinhalt {
            konto_id: konto_id.into(),
            art: Schreibart::Neu,
            bezug_nachricht_id: None,
            an: "Max Muster <max@beispiel.de>, Ev".into(),
            kopie: String::new(),
            blindkopie: "geheim@beispiel.de".into(),
            betreff: "Angebot".into(),
            text: text.into(),
            mit_signatur: false,
        }
    }

    /// Legt eine Nachricht samt Rohfassung in einen Ordner, wie Abgleich und
    /// Öffnen es täten.
    fn nachricht_ablegen(kern: &Kern, konto_id: &str, pfad: &str, uid: &str, roh: &str) -> String {
        let ordner_id = format!("{konto_id}/{pfad}");
        let id = format!("{ordner_id}/{uid}");
        let mut speicher = kern.speicher().expect("Speicher");
        speicher
            .ordner_sichern(&ordner_id, konto_id, pfad, '/')
            .expect("Ordner");
        speicher
            .nachrichten_schreiben(&[mail_store::Nachrichtenzeile {
                id: id.clone(),
                konto_id: konto_id.into(),
                ordner_id,
                server_kennung: uid.into(),
                message_id: Some(format!("m{uid}@beispiel.de")),
                thread_schluessel: format!("t{uid}"),
                betreff: "Frage".into(),
                betreff_normalisiert: "frage".into(),
                von_name: None,
                von_adresse: "kunde@beispiel.de".into(),
                gesendet_am: 1_797_000_000_000,
                groesse: 1,
                flaggen: String::new(),
                gelesen: true,
                markiert: false,
                hat_anhang: false,
            }])
            .expect("Nachricht");
        speicher
            .koerper_schreiben(&id, None, None, roh.replace('\n', "\r\n").as_bytes())
            .expect("Körper");
        id
    }

    const MIT_ANHANG: &str = "From: kunde@beispiel.de\nTo: ich@beispiel.de\nSubject: Frage\n\
        Message-ID: <m1@beispiel.de>\nReferences: <m0@beispiel.de>\nMIME-Version: 1.0\n\
        Content-Type: multipart/mixed; boundary=x\n\n--x\nContent-Type: text/plain\n\nHallo\n\
        --x\nContent-Type: application/pdf; name=a.pdf\n\
        Content-Disposition: attachment; filename=a.pdf\n\nPDF\n--x--\n";

    #[tokio::test]
    async fn ein_entwurf_uebersteht_den_neustart_ohne_netz() {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = kern_in(verzeichnis.path());
        let konto_id = konto(&kern).await;
        let geschrieben = inhalt(&konto_id, "Guten Tag,\n\nhalber Satz");
        kern.entwurf_speichern("e1".into(), 1, geschrieben.clone())
            .await
            .expect("speichern");
        kern.entwurf_anhaengen(
            "e1".into(),
            vec![Datei {
                dateiname: "plan.txt".into(),
                medientyp: None,
                inhalt: b"Plan".to_vec(),
            }],
        )
        .await
        .expect("anhängen");
        // Der Server ist nicht da — das darf den Entwurf nicht kosten.
        assert!(kern.entwuerfe_abgleichen(konto_id.clone()).await.is_err());
        drop(kern);

        let kern = kern_in(verzeichnis.path());
        let ordner_id = format!("{konto_id}/Drafts");
        let liste = kern.entwuerfe(ordner_id.clone()).await.expect("Liste");
        assert_eq!(liste.len(), 1);
        assert_eq!(liste[0].beteiligte, ["An: Max Muster"]);
        assert!(liste[0].hat_anhang);
        let offen = kern
            .entwurf_oeffnen(ordner_id, liste[0].thread_id.clone())
            .await
            .expect("öffnen");
        assert_eq!(offen.inhalt, geschrieben, "auch das halb fertige An-Feld");
        assert_eq!(offen.stand, 1);
        assert_eq!(offen.anhaenge[0].dateiname, "plan.txt");
    }

    #[tokio::test]
    async fn verworfen_ist_weg_und_bleibt_weg() {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = kern_in(verzeichnis.path());
        let konto_id = konto(&kern).await;
        kern.entwurf_speichern("e1".into(), 1, inhalt(&konto_id, "eins"))
            .await
            .expect("speichern");
        kern.entwurf_verwerfen("e1".into())
            .await
            .expect("verwerfen");
        kern.entwurf_speichern("e1".into(), 2, inhalt(&konto_id, "Nachzügler"))
            .await
            .expect("kein Fehler");
        assert!(
            kern.entwuerfe(format!("{konto_id}/Drafts"))
                .await
                .expect("Liste")
                .is_empty()
        );
        assert!(kern.entwurf_senden("e1".into()).await.is_err());
    }

    #[tokio::test]
    async fn der_bezug_gilt_auch_wenn_das_original_weg_ist() {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = kern_in(verzeichnis.path());
        let konto_id = konto(&kern).await;
        let original = nachricht_ablegen(&kern, &konto_id, "INBOX", "1", MIT_ANHANG);
        for (id, art) in [
            ("a", Schreibart::Antworten),
            ("w", Schreibart::Weiterleiten),
        ] {
            kern.entwurf_speichern(
                id.into(),
                1,
                Entwurfsinhalt {
                    art,
                    bezug_nachricht_id: Some(original.clone()),
                    ..inhalt(&konto_id, "Antwort")
                },
            )
            .await
            .expect("speichern");
        }
        kern.speicher()
            .expect("Speicher")
            .nachricht_vergessen(&original)
            .expect("archiviert");

        let antwort = kern.entwurf_zeile("a").expect("Antwort");
        assert_eq!(antwort.antwort_auf.as_deref(), Some("m1@beispiel.de"));
        assert_eq!(kette_lesen(&antwort.kette_json), ["m0@beispiel.de"]);
        assert!(!antwort.hat_anhang, "wer antwortet, schickt nichts zurück");
        // Die Anhänge des Originals, einmal — auch nach einem zweiten Versuch.
        kern.bezug_uebernehmen("w", true)
            .await
            .expect("zweites Mal");
        let anhaenge = kern.entwurf_anhaenge("w").expect("Anhänge");
        assert_eq!(anhaenge.len(), 1);
        assert_eq!(anhaenge[0].dateiname, "a.pdf");
    }

    #[tokio::test]
    async fn fehlt_das_original_ist_der_text_trotzdem_sicher() {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = kern_in(verzeichnis.path());
        let konto_id = konto(&kern).await;
        kern.entwurf_speichern(
            "a".into(),
            1,
            Entwurfsinhalt {
                art: Schreibart::Antworten,
                bezug_nachricht_id: Some(format!("{konto_id}/INBOX/99")),
                ..inhalt(&konto_id, "Antwort")
            },
        )
        .await
        .expect("speichern");
        assert_eq!(kern.entwurf_zeile("a").expect("da").felder.text, "Antwort");
        // Gesendet wird so nicht: Beim Empfänger wäre es ein neues Gespräch.
        assert!(matches!(
            kern.entwurf_senden("a".into()).await,
            Err(Fehler::NichtGefunden { .. })
        ));
    }

    #[tokio::test]
    async fn ein_entwurf_von_einem_anderen_geraet_wird_zum_eigenen() {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = kern_in(verzeichnis.path());
        let konto_id = konto(&kern).await;
        let nachricht_id = nachricht_ablegen(
            &kern,
            &konto_id,
            "Drafts",
            "5",
            "From: ich@beispiel.de\nTo: \"Muster, Max\" <max@beispiel.de>\n\
             Bcc: chef@beispiel.de\nSubject: Re: Frage\nIn-Reply-To: <m1@beispiel.de>\n\
             References: <m0@beispiel.de> <m1@beispiel.de>\nMIME-Version: 1.0\n\
             Content-Type: text/html; charset=utf-8\n\n<p>Guten <b>Tag</b></p>\n",
        );
        let ordner_id = format!("{konto_id}/Drafts");
        let liste = kern.entwuerfe(ordner_id.clone()).await.expect("Liste");
        assert_eq!(liste[0].thread_id, nachricht_id);
        assert_eq!(liste[0].beteiligte, ["An: Muster, Max"]);

        // Auch über die Gesprächskennung, wie ein Suchtreffer sie trägt.
        let offen = kern
            .entwurf_oeffnen(ordner_id.clone(), "t5".into())
            .await
            .expect("öffnen");
        assert_eq!(offen.inhalt.an, "\"Muster, Max\" <max@beispiel.de>");
        assert_eq!(offen.inhalt.blindkopie, "chef@beispiel.de");
        assert_eq!(offen.inhalt.art, Schreibart::Antworten);
        assert!(offen.inhalt.text.contains("Guten Tag"));
        assert!(offen.verliert_formatierung);
        let zeile = kern.entwurf_zeile(&offen.id).expect("Zeile");
        assert_eq!(zeile.antwort_auf.as_deref(), Some("m1@beispiel.de"));

        // Öffnen allein ändert nichts, und ein zweites Mal ist derselbe.
        assert!(
            kern.speicher()
                .expect("Speicher")
                .entwuerfe_hochzuladende(&konto_id)
                .expect("offene")
                .is_empty()
        );
        let liste = kern.entwuerfe(ordner_id.clone()).await.expect("Liste");
        assert_eq!(liste.len(), 1);
        let wieder = kern
            .entwurf_oeffnen(ordner_id, nachricht_id)
            .await
            .expect("wieder");
        assert_eq!(wieder.id, offen.id);
    }

    #[tokio::test]
    async fn die_kopie_beim_server_kommt_unveraendert_wieder_heraus() {
        let text = "Grüße,\n  eingerückt  \n\n.\nFrom hier\n-- \nBastian\n\n> Zitat";
        let an = schreiben::adressen_soweit_gueltig("Max <max@beispiel.de>, halb");
        let blind = schreiben::adressen_soweit_gueltig("chef@beispiel.de");
        let roh = schreiben::bauen_mit_kennung(
            &schreiben::Ausgang {
                von_name: None,
                von_adresse: "ich@beispiel.de",
                an: &an,
                kopie: &[],
                blindkopie: &blind,
                betreff: "Übersicht",
                text,
                bezug: Some("m1@beispiel.de"),
                references: &[],
                beilagen: &[],
                gesendet_am: 1_797_000_000_000,
                signatur: None,
            },
            true,
            "entwurf.e.1@rustymail",
        );
        assert!(String::from_utf8_lossy(&roh).contains("Message-ID: <entwurf.e.1@rustymail>"));
        let gelesen = entwurf_lesen(&roh).expect("lesen");
        assert_eq!(gelesen.felder.text, text);
        assert_eq!(gelesen.felder.betreff, "Übersicht");
        assert_eq!(gelesen.felder.an, "Max <max@beispiel.de>");
        assert_eq!(gelesen.felder.blindkopie, "chef@beispiel.de");
        assert_eq!(gelesen.antwort_auf.as_deref(), Some("m1@beispiel.de"));
        assert!(!gelesen.formatiert);
    }

    #[tokio::test]
    async fn zu_grosse_anhaenge_kommen_gar_nicht_erst_in_den_entwurf() {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = kern_in(verzeichnis.path());
        let konto_id = konto(&kern).await;
        kern.entwurf_speichern("e".into(), 1, inhalt(&konto_id, "x"))
            .await
            .expect("speichern");
        let halb = || Datei {
            dateiname: "halb.bin".into(),
            medientyp: None,
            inhalt: vec![0; 15 * 1024 * 1024],
        };
        let anhaenge = kern
            .entwurf_anhaengen("e".into(), vec![halb()])
            .await
            .expect("eine passt");
        assert!(
            kern.entwurf_anhaengen("e".into(), vec![halb()])
                .await
                .is_err()
        );
        assert_eq!(kern.entwurf_anhaenge("e").expect("Anhänge").len(), 1);
        let rest = kern
            .entwurf_anhang_entfernen("e".into(), anhaenge[0].id.clone())
            .await
            .expect("entfernen");
        assert!(rest.is_empty());
    }

    #[tokio::test]
    async fn die_signatur_steht_in_jeder_vorlage() {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = kern_in(verzeichnis.path());
        let konto_id = konto(&kern).await;
        let original = nachricht_ablegen(&kern, &konto_id, "INBOX", "1", MIT_ANHANG);
        let vorlage = |art| kern.schreibvorlage(konto_id.clone(), art, Some(original.clone()));
        assert_eq!(vorlage(Schreibart::Neu).await.expect("leer").signatur, None);

        kern.signatur_setzen(konto_id.clone(), Some("Viele Grüße\r\nBastian\n\n".into()))
            .await
            .expect("setzen");
        for art in [
            Schreibart::Neu,
            Schreibart::Antworten,
            Schreibart::Weiterleiten,
        ] {
            assert_eq!(
                vorlage(art).await.expect("Vorlage").signatur.as_deref(),
                Some("-- \nViele Grüße\nBastian")
            );
        }
        assert_eq!(
            kern.konto_einstellungen(konto_id.clone())
                .await
                .expect("Einstellungen")
                .signatur
                .as_deref(),
            Some("Viele Grüße\nBastian")
        );
        kern.signatur_setzen(konto_id.clone(), Some("  \n".into()))
            .await
            .expect("leeren");
        assert_eq!(vorlage(Schreibart::Neu).await.expect("leer").signatur, None);
    }

    fn png(breite: u32, hoehe: u32) -> Vec<u8> {
        let mut daten = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        daten.extend(breite.to_be_bytes());
        daten.extend(hoehe.to_be_bytes());
        daten.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        daten
    }

    /// Eine HTML-Signatur mit Logo: bereinigt gespeichert, nicht im Text der
    /// Vorlage, beim Bauen als alternative + related mit passender cid, und
    /// beim Wiederöffnen des Entwurfs nicht doppelt.
    #[tokio::test]
    async fn eine_html_signatur_geht_mit_logo_und_kommt_nicht_doppelt_zurueck() {
        use crate::signatur::Signaturart;

        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = kern_in(verzeichnis.path());
        let konto_id = konto(&kern).await;
        kern.signatur_setzen(konto_id.clone(), Some("Alter Text".into()))
            .await
            .expect("Text");

        let signatur = kern
            .html_signatur_setzen(
                konto_id.clone(),
                r#"<p><b>Bastian Henneberg</b><br>Peppermint Digital</p><script>alert(1)</script><img src="x.png" onerror="stehlen()">"#.into(),
            )
            .await
            .expect("HTML");
        assert_eq!(signatur.art, Signaturart::Html);
        let html = signatur.html.clone().expect("HTML");
        for weg in ["<script", "alert", "onerror", "x.png"] {
            assert!(!html.contains(weg), "{weg}: {html}");
        }
        assert!(!signatur.hinweise.is_empty());
        assert_eq!(signatur.text.as_deref(), Some("Alter Text"), "Text bleibt");

        let signatur = kern
            .signatur_bild_einfuegen(
                konto_id.clone(),
                Datei {
                    dateiname: "logo.png".into(),
                    medientyp: None,
                    inhalt: png(1200, 400),
                },
            )
            .await
            .expect("Bild");
        assert_eq!(signatur.bilder.len(), 1);
        let cid = signatur.bilder[0].content_id.clone();
        let html = signatur.html.clone().expect("HTML");
        assert!(html.contains(&format!("src=\"cid:{cid}\"")), "{html}");
        assert!(html.contains("width=\"600\" height=\"200\""), "Retina halbiert: {html}");
        assert_eq!(
            signatur.textfassung,
            "Bastian Henneberg\nPeppermint Digital"
        );
        let zu_gross = kern
            .signatur_bild_einfuegen(
                konto_id.clone(),
                Datei {
                    dateiname: "foto.png".into(),
                    medientyp: None,
                    inhalt: png(4000, 3000),
                },
            )
            .await
            .expect_err("zu groß");
        assert!(zu_gross.to_string().contains("4000 × 3000"), "{zu_gross}");

        let vorlage = kern
            .schreibvorlage(konto_id.clone(), Schreibart::Neu, None)
            .await
            .expect("Vorlage");
        assert!(vorlage.html_signatur);
        assert_eq!(vorlage.signatur, None, "nicht im Text");

        // Gebaut wie beim Versand: mit Anhang, mit Zitat.
        let teil = kern
            .signaturteil(&konto_id, true)
            .expect("lesen")
            .expect("da");
        assert!(kern.signaturteil(&konto_id, false).expect("lesen").is_none());
        let text = "Danke!\n\nAm 13.12.2026 um 10:00 schrieb k@beispiel.de:\n> Hallo";
        let an = schreiben::adressen_soweit_gueltig("max@beispiel.de");
        let beilagen = vec![Beilage {
            dateiname: "angebot.pdf".into(),
            medientyp: "application/pdf".into(),
            inhalt: b"%PDF-1.4".to_vec(),
        }];
        let roh = schreiben::bauen_mit_kennung(
            &schreiben::Ausgang {
                von_name: None,
                von_adresse: "ich@beispiel.de",
                an: &an,
                kopie: &[],
                blindkopie: &[],
                betreff: "Angebot",
                text,
                bezug: None,
                references: &[],
                beilagen: &beilagen,
                gesendet_am: 1_797_000_000_000,
                signatur: Some(&teil),
            },
            true,
            "entwurf.e.2@rustymail",
        );
        let quelle = String::from_utf8_lossy(&roh).into_owned();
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
            "Aufbau stimmt nicht: {reihenfolge:?}\n{quelle}"
        );
        assert!(quelle.contains(&format!("Content-ID: <{cid}>")), "{quelle}");

        let nachricht = MessageParser::default().parse(&roh).expect("zerlegbar");
        let html_teil = nachricht.body_html(0).expect("HTML-Teil");
        assert!(html_teil.contains(&format!("cid:{cid}")), "{html_teil}");
        let sig = html_teil.find("Bastian Henneberg").expect("Signatur im HTML");
        assert!(html_teil.find("Danke!").expect("Text") < sig);
        assert!(sig < html_teil.find("<blockquote").expect("Zitat"));
        let klartext = nachricht.body_text(0).expect("Textteil");
        assert!(
            klartext.contains("Danke!\n\n-- \nBastian Henneberg\nPeppermint Digital\n\nAm 13.12.2026")
                || klartext.contains(
                    "Danke!\r\n\r\n-- \r\nBastian Henneberg\r\nPeppermint Digital\r\n\r\nAm 13.12.2026"
                ),
            "{klartext:?}"
        );
        // Beim Lesen ist das Logo kein Anhang, die PDF schon.
        let zerlegung = koerper::zerlegen(&roh, "n").expect("zerlegt");
        let sichtbar: Vec<_> = zerlegung.anhaenge.iter().filter(|a| !a.inline).collect();
        assert_eq!(sichtbar.len(), 1);
        assert_eq!(sichtbar[0].dateiname, "angebot.pdf");

        // Wiederöffnen (Entwurf vom Server): Text ohne Signatur, Signatur an,
        // das Logo kein Anhang.
        let gelesen = entwurf_lesen(&roh).expect("lesen");
        assert_eq!(gelesen.felder.text, text);
        assert!(gelesen.felder.mit_signatur);
        assert!(!gelesen.formatiert, "die eigene Signatur ist keine Formatierung");
        assert_eq!(gelesen.beilagen.len(), 1);
        assert_eq!(gelesen.beilagen[0].dateiname, "angebot.pdf");

        // Zurück auf Text: Die Vorlage hat wieder die Klartext-Signatur.
        kern.signatur_art_setzen(konto_id.clone(), Signaturart::Text)
            .await
            .expect("Text");
        let vorlage = kern
            .schreibvorlage(konto_id.clone(), Schreibart::Neu, None)
            .await
            .expect("Vorlage");
        assert!(!vorlage.html_signatur);
        assert_eq!(vorlage.signatur.as_deref(), Some("-- \nAlter Text"));
        assert!(kern.signaturteil(&konto_id, true).expect("lesen").is_none());
    }

    #[test]
    fn ein_mitgetippter_trenner_steht_nicht_doppelt() {
        assert_eq!(
            schreiben::signaturblock("--\nBastian").as_deref(),
            Some("-- \nBastian")
        );
        assert_eq!(schreiben::signaturblock("-- "), None);
    }
}
