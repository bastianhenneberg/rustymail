//! Die Fassade. Alles, was die Oberflächen aufrufen, steht hier.
//!
//! Regeln für diese Datei:
//!
//! 1. **Befehle rein, Ansichten raus.** Keine Zugriffsfunktionen auf einzelne
//!    Felder, keine Handles auf innere Objekte. Ein Kern, der `betreff(id)`
//!    einzeln anbietet, wird von der Liste pro Zeile mehrfach gerufen.
//! 2. **Nichts Blockierendes.** Jede Methode, die Netz oder Platte berührt,
//!    ist `async`; UniFFI macht daraus Swift-`async` und Kotlin-`suspend`.
//! 3. **Keine Panik.** Fehler werden zurückgegeben. Eine Panik über die
//!    FFI-Grenze ist undefiniertes Verhalten, über JNI bringt sie die
//!    Laufzeitumgebung um — auf dem Gerät sieht beides aus wie ein Absturz
//!    ohne Ursache.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use mail_proto::{Kontobackend, Zugang};
use mail_store::{KontoZeile, Speicher};
use mail_sync::threading;

use crate::abgleich;
use crate::anhang::{self, Anhanginhalt};
use crate::anmeldung::{ANMELDUNG_NOETIG, ANMELDUNG_NOETIG_TEXT, Anmeldungen};
use crate::ansicht::Adresse;
use crate::ansicht::{
    Gesundheit, KontoAnsicht, NachrichtAnsicht, OrdnerAnsicht, Ordnerrolle, Suchergebnis,
    Suchtreffer, ThreadSeite, ThreadZeile,
};
use crate::beobachter::{self, Beobachtung};
use crate::ereignis::EreignisHoerer;
use crate::fehler::{Ergebnis, Fehler};
use crate::koerper;
use crate::konto::{
    Kontoaenderung, Kontoeinstellungen, Kontoentwurf, Protokoll, Verbindungsdaten,
    name_oder_nichts, tresor_kennung,
};
use crate::schreiben::{self, Schreibart, Schreibvorlage, Sendeauftrag};
use crate::suche;
use crate::tresor::Tresor;

#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Einrichtung {
    /// Wohin die lokale Datenbank gehört. Auf Mobile das von der Plattform
    /// zugewiesene Verzeichnis — der Kern darf sich keines aussuchen.
    pub datenverzeichnis: String,
}

#[cfg_attr(feature = "ffi", derive(uniffi::Object))]
pub struct Kern {
    speicher: Mutex<Speicher>,
    /// Ein Backend je Konto, wiederverwendet. Beide Protokolle sind darauf
    /// gebaut: IMAP hält seine angemeldete Verbindung, JMAP seine Sitzung
    /// und seine offenen HTTPS-Verbindungen. Wer für jede Anfrage ein neues
    /// baut, bezahlt jedes Mal Verbindungsaufbau, Verschlüsselung und
    /// Anmeldung — gemessen am 14.12.2026 rund 100 ms je Schritt, auch für
    /// Anfragen, die selbst nur einen Bruchteil davon brauchen.
    backends: Mutex<HashMap<String, Arc<dyn Kontobackend>>>,
    pub(crate) tresor: Arc<dyn Tresor>,
    pub(crate) hoerer: Arc<dyn EreignisHoerer>,
    /// Laufende Browser-Anmeldungen und die Zugriffstoken danach.
    pub(crate) anmeldungen: Anmeldungen,
    /// Für die Tokenquelle in den Backends, die zum Kern zurück muss.
    pub(crate) selbst: Weak<Kern>,
    /// Eine Sperre je Ordner für `abgleichen`. Der Beobachter gleicht im
    /// Hintergrund ab, die Oberfläche beim Ordnerwechsel — gleichzeitig auf
    /// demselben Ordner rechneten beide vom selben alten Stand aus.
    abgleich_sperren: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Wann je Konto zuletzt beim Server nach fremd Geschlummertem gesehen
    /// wurde (`schlummer_wecken`).
    pub(crate) schlummer_blick: Mutex<HashMap<String, i64>>,
    /// Wann aus einem Abgleich `NeuePost` wird (siehe `neue_post`).
    pub(crate) postbuch: crate::neue_post::Postbuch,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    #[cfg_attr(feature = "ffi", uniffi::constructor)]
    pub fn neu(
        einrichtung: Einrichtung,
        tresor: Arc<dyn Tresor>,
        hoerer: Arc<dyn EreignisHoerer>,
    ) -> Ergebnis<Arc<Self>> {
        let verzeichnis = PathBuf::from(&einrichtung.datenverzeichnis);
        std::fs::create_dir_all(&verzeichnis).map_err(|fehler| Fehler::Speicher {
            grund: format!("{} ist nicht anlegbar: {fehler}", verzeichnis.display()),
        })?;

        let speicher =
            Speicher::oeffnen(&verzeichnis.join("postfach.sqlite3")).map_err(|fehler| {
                Fehler::Speicher {
                    grund: fehler.to_string(),
                }
            })?;

        if let Err(fehler) =
            speicher.entwuerfe_aufraeumen(jetzt_ms() - crate::entwurf::RIEGEL_BLEIBT_MS)
        {
            tracing::warn!(%fehler, "Alte Entwürfe nicht aufgeräumt");
        }

        let kern = Arc::new_cyclic(|selbst| Self {
            speicher: Mutex::new(speicher),
            backends: Mutex::new(HashMap::new()),
            tresor,
            hoerer,
            anmeldungen: Anmeldungen::default(),
            selbst: selbst.clone(),
            abgleich_sperren: Mutex::new(HashMap::new()),
            schlummer_blick: Mutex::new(HashMap::new()),
            postbuch: Default::default(),
        });
        #[cfg(feature = "test-support")]
        kern.testanbieter_laden(&verzeichnis);
        Ok(kern)
    }

    pub async fn konten(&self) -> Ergebnis<Vec<KontoAnsicht>> {
        let zeilen = self
            .speicher()?
            .konten()
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;

        Ok(zeilen.into_iter().map(als_ansicht).collect())
    }

    /// Legt ein Konto an und gibt seine Kennung zurück.
    ///
    /// Die Reihenfolge ist Absicht: **erst der Tresor, dann die Zeile.**
    /// Scheitert der Tresor, gibt es kein Konto, das auf ein Geheimnis zeigt,
    /// welches nicht existiert — die Oberfläche zeigte sonst ein Postfach,
    /// das sich bei jedem Verbindungsversuch wortlos weigert. Scheitert
    /// umgekehrt die Zeile, wird der Tresoreintrag wieder entfernt; bleibt er
    /// liegen, sammelt sich im Schlüsselbund des Benutzers Müll an, den
    /// niemand mehr zuordnen kann.
    pub async fn konto_anlegen(&self, entwurf: Kontoentwurf) -> Ergebnis<String> {
        if entwurf.adresse.trim().is_empty() {
            return Err(Fehler::NichtGefunden {
                was: "eine Adresse".into(),
            });
        }

        let id = uuid::Uuid::new_v4().to_string();
        let kennung = tresor_kennung(&id);

        self.tresor
            .schreib(kennung.clone(), entwurf.geheimnis.clone())?;

        let zugang_json =
            serde_json::to_string(&entwurf.verbindung).map_err(|fehler| Fehler::Speicher {
                grund: format!("Verbindungsdaten nicht schreibbar: {fehler}"),
            })?;

        let zeile = KontoZeile {
            id: id.clone(),
            beschriftung: if entwurf.beschriftung.trim().is_empty() {
                entwurf.adresse.clone()
            } else {
                entwurf.beschriftung.clone()
            },
            adresse: entwurf.adresse.clone(),
            protokoll: entwurf.protokoll.als_text().to_owned(),
            zugang_json: Some(zugang_json),
            tresor_kennung: Some(kennung.clone()),
            zuletzt_geprueft_am: None,
            gesundheit: None,
            absendername: name_oder_nichts(entwurf.absendername.clone()),
        };

        let geschrieben = self.speicher().and_then(|speicher| {
            speicher
                .konto_schreiben(&zeile)
                .map_err(|fehler| Fehler::Speicher {
                    grund: fehler.to_string(),
                })
        });

        if let Err(fehler) = geschrieben {
            let _ = self.tresor.loesche(kennung);
            return Err(fehler);
        }

        Ok(id)
    }

    /// Die Einstellungen eines Kontos, ohne Geheimnis.
    pub async fn konto_einstellungen(&self, konto_id: String) -> Ergebnis<Kontoeinstellungen> {
        let zeile = self.konto_zeile(&konto_id)?;
        let verbindung = verbindungsdaten_lesen(&zeile)?;
        Ok(Kontoeinstellungen {
            id: zeile.id,
            beschriftung: zeile.beschriftung,
            adresse: zeile.adresse,
            absendername: zeile.absendername,
            protokoll: Protokoll::aus_text(&zeile.protokoll),
            verbindung,
            signatur: self
                .speicher()?
                .signatur(&konto_id)
                .map_err(speicherfehler)?,
        })
    }

    /// Ändert ein Konto.
    ///
    /// Zeigt das Konto danach auf einen anderen Server (anderes Protokoll,
    /// anderer Rechner, anderer Benutzer), wird der lokale Bestand geleert:
    /// Die gespeicherten Kennungen gelten dort nicht.
    ///
    /// Das Geheimnis wird wie beim Anlegen ZUERST geschrieben und bei einem
    /// Fehlschlag der Zeile wiederhergestellt — sonst stünde ein Konto mit
    /// alten Verbindungsdaten und neuem Passwort da, das zu keinem Server
    /// passt.
    pub async fn konto_bearbeiten(
        &self,
        konto_id: String,
        mut aenderung: Kontoaenderung,
    ) -> Ergebnis<()> {
        self.backend_vergessen(&konto_id);
        let adresse = aenderung.adresse.trim().to_owned();
        if adresse.is_empty() {
            return Err(Fehler::Eingabe {
                grund: "Das Konto braucht eine Adresse.".into(),
            });
        }
        if aenderung.verbindung.host.trim().is_empty() {
            return Err(Fehler::Eingabe {
                grund: "Das Konto braucht einen Server.".into(),
            });
        }

        let alt = self.konto_zeile(&konto_id)?;
        let alte_verbindung = verbindungsdaten_lesen(&alt).ok();
        // Server und Zugang eines im Browser angemeldeten Kontos gehören der
        // Anmeldung. Ein hier eingetipptes Passwort überschriebe das
        // Refresh-Token, und das Konto wäre ausgesperrt.
        if let Some(vorher) = alte_verbindung.as_ref().filter(|v| v.anbieter.is_some()) {
            aenderung.verbindung = vorher.clone();
            aenderung.geheimnis = None;
        }
        let neues_protokoll = aenderung.protokoll.als_text();
        let server_gewechselt = alt.protokoll != neues_protokoll
            || alte_verbindung.as_ref().is_none_or(|vorher| {
                vorher.host != aenderung.verbindung.host
                    || vorher.port != aenderung.verbindung.port
                    || vorher.benutzer != aenderung.verbindung.benutzer
                    || vorher.jmap_sitzung != aenderung.verbindung.jmap_sitzung
            });

        let kennung = alt
            .tresor_kennung
            .clone()
            .unwrap_or_else(|| tresor_kennung(&konto_id));
        let neues_geheimnis = aenderung
            .geheimnis
            .clone()
            .filter(|geheimnis| !geheimnis.is_empty());
        let altes_geheimnis = match &neues_geheimnis {
            Some(geheimnis) => {
                let vorher = self.tresor.lies(kennung.clone())?;
                self.tresor.schreib(kennung.clone(), geheimnis.clone())?;
                Some(vorher)
            }
            None => None,
        };

        let zugang_json =
            serde_json::to_string(&aenderung.verbindung).map_err(|fehler| Fehler::Speicher {
                grund: format!("Verbindungsdaten nicht schreibbar: {fehler}"),
            })?;
        let zeile = KontoZeile {
            id: konto_id.clone(),
            beschriftung: if aenderung.beschriftung.trim().is_empty() {
                adresse.clone()
            } else {
                aenderung.beschriftung.trim().to_owned()
            },
            adresse,
            protokoll: neues_protokoll.to_owned(),
            zugang_json: Some(zugang_json),
            tresor_kennung: Some(kennung.clone()),
            // Nach einer Änderung weiss niemand, ob es noch geht.
            zuletzt_geprueft_am: None,
            gesundheit: None,
            absendername: name_oder_nichts(aenderung.absendername),
        };

        let geschrieben = self.speicher().and_then(|speicher| {
            let speicherfehler = |fehler: mail_store::Speicherfehler| Fehler::Speicher {
                grund: fehler.to_string(),
            };
            speicher.konto_schreiben(&zeile).map_err(speicherfehler)?;
            if server_gewechselt {
                speicher
                    .konto_bestand_leeren(&konto_id)
                    .map_err(speicherfehler)?;
            }
            Ok(())
        });

        if let Err(fehler) = geschrieben {
            match altes_geheimnis {
                Some(Some(vorher)) => {
                    let _ = self.tresor.schreib(kennung, vorher);
                }
                Some(None) => {
                    let _ = self.tresor.loesche(kennung);
                }
                None => {}
            }
            return Err(fehler);
        }

        if server_gewechselt {
            tracing::info!(%konto_id, "Konto zeigt auf einen anderen Server — Bestand geleert");
        }
        Ok(())
    }

    /// Meldet sich bei einem gespeicherten Konto an, liest und sendet nichts,
    /// und merkt sich das Ergebnis. Ein Fehlschlag ist hier kein Fehler,
    /// sondern das Ergebnis: `Gesundheit::Kaputt` mit dem Grund.
    pub async fn verbindung_pruefen(&self, konto_id: String) -> Ergebnis<Gesundheit> {
        // Ein eigenes Backend, nicht das gemerkte: Eine Prüfung soll sich
        // wirklich anmelden, nicht eine Verbindung von vor einer Stunde
        // bestätigen.
        let ergebnis = match self.backend_neu(&konto_id) {
            Ok(backend) => backend.pruefen().await.map_err(Fehler::from),
            Err(fehler) => Err(fehler),
        };
        let (gesundheit, merken) = match ergebnis {
            Ok(()) => (Gesundheit::Gut, "gut".to_owned()),
            Err(_) if self.abgewiesen(&konto_id).await => (
                Gesundheit::AnmeldungNoetig {
                    grund: ANMELDUNG_NOETIG_TEXT.to_owned(),
                },
                ANMELDUNG_NOETIG.to_owned(),
            ),
            Err(fehler) => {
                let grund = fehler.to_string();
                (
                    Gesundheit::Kaputt {
                        grund: grund.clone(),
                    },
                    grund,
                )
            }
        };
        self.speicher()?
            .gesundheit_merken(&konto_id, &merken, jetzt_ms())
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;
        Ok(gesundheit)
    }

    /// Prüft Verbindungsdaten, BEVOR sie gespeichert werden. Mit `konto_id`
    /// und leerem Geheimnis gilt das gespeicherte Passwort dieses Kontos —
    /// beim Bearbeiten muss niemand es neu eintippen, um zu prüfen.
    pub async fn entwurf_pruefen(
        &self,
        entwurf: Kontoentwurf,
        konto_id: Option<String>,
    ) -> Ergebnis<Gesundheit> {
        let backend = match (entwurf.geheimnis.is_empty(), konto_id) {
            // Im Browser angemeldet: Geprüft wird der gespeicherte Zugang,
            // denn einen anderen kann das Formular nicht eingeben.
            (_, Some(konto_id)) if entwurf.verbindung.anbieter.is_some() => {
                self.backend_neu(&konto_id)?
            }
            (true, Some(konto_id)) => backend_bauen(
                entwurf.protokoll,
                &entwurf.verbindung,
                self.zugang(&konto_id)?.1,
                None,
            ),
            _ => backend_bauen(
                entwurf.protokoll,
                &entwurf.verbindung,
                entwurf.geheimnis.clone(),
                None,
            ),
        };
        Ok(match backend.pruefen().await {
            Ok(()) => Gesundheit::Gut,
            Err(fehler) => Gesundheit::Kaputt {
                grund: Fehler::from(fehler).to_string(),
            },
        })
    }

    /// Entfernt das Konto, alles daran Hängende und den Tresoreintrag.
    pub async fn konto_entfernen(&self, konto_id: String) -> Ergebnis<()> {
        self.backend_vergessen(&konto_id);
        let kennung = self
            .speicher()?
            .konto(&konto_id)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?
            .and_then(|zeile| zeile.tresor_kennung)
            .unwrap_or_else(|| tresor_kennung(&konto_id));

        let geloescht = self
            .speicher()?
            .konto_loeschen(&konto_id)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;

        if !geloescht {
            return Err(Fehler::NichtGefunden {
                was: format!("Konto {konto_id}"),
            });
        }
        self.token_vergessen(&konto_id);

        // Der Tresoreintrag wird NACH der Zeile entfernt und sein Fehlschlag
        // nicht weitergegeben: Das Konto ist weg, und ein Geheimnis ohne
        // Konto ist unschön, aber nicht gefährlich. Die andere Reihenfolge
        // könnte ein Konto zurücklassen, dessen Geheimnis fehlt.
        if let Err(fehler) = self.tresor.loesche(kennung) {
            tracing::warn!(%konto_id, %fehler, "Tresoreintrag blieb liegen");
        }

        Ok(())
    }

    pub async fn ordner(&self, konto_id: String) -> Ergebnis<Vec<OrdnerAnsicht>> {
        let backend = self.backend(&konto_id)?;
        let ordner = backend.ordner().await?;
        // Nennt der Server keinen Entwürfe-Ordner, gilt der mit dem üblichen
        // Namen — derselbe, in den der Kern die Entwürfe legt.
        let entwuerfe = ordner_mit_rolle(&ordner, "drafts");
        // Ebenso „Gesendet“: Aus ihm kommen die eigenen Antworten eines
        // Gesprächs, und der Hintergrund gleicht ihn deshalb mit ab.
        if let Some(gesendet) = ordner_mit_rolle(&ordner, "sent") {
            self.postbuch
                .gesendet_merken(&konto_id, &format!("{konto_id}/{gesendet}"));
        }
        let lokal = self
            .speicher()?
            .ungelesen_je_ordner(&konto_id)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;

        Ok(ordner
            .into_iter()
            .map(|ordner| {
                let id = format!("{konto_id}/{}", ordner.pfad);
                // Was der Server zählt, gilt (JMAP liefert es mit, und es
                // umfasst auch, was hier noch nicht abgeglichen ist). Meldet
                // er nichts — IMAP fragt nicht eigens nach —, zählt der
                // eigene Bestand.
                let ungelesen = if ordner.ungelesen > 0 {
                    ordner.ungelesen
                } else {
                    lokal.get(&id).copied().unwrap_or(0)
                };
                (id, ordner, ungelesen)
            })
            .map(|(id, ordner, ungelesen)| OrdnerAnsicht {
                // Die Kennung trägt das Konto mit: Zwei Konten haben beide
                // eine INBOX, und die Oberfläche hält nur diese Zeichenkette
                // in der Hand.
                id,
                beschriftung: ordner.name.clone(),
                rolle: if entwuerfe.as_ref() == Some(&ordner.pfad) {
                    Ordnerrolle::Entwuerfe
                } else if crate::schlummern::ist_schlummer_ordner(&ordner) {
                    Ordnerrolle::Schlummern
                } else {
                    rolle(&ordner)
                },
                pfad: ordner.pfad,
                gesamt: ordner.gesamt,
                ungelesen,
            })
            .inspect(|ansicht| {
                if ansicht.rolle == Ordnerrolle::Eingang {
                    self.postbuch.eingang_merken(&konto_id, &ansicht.id);
                }
            })
            .collect())
    }

    /// Lädt die Körper der neuesten Nachrichten eines Ordners vor, damit
    /// das Öffnen nicht auf den Server wartet. Gibt zurück, wie viele geholt
    /// wurden. Gedacht für den Hintergrund nach einem Abgleich: Ein Fehler
    /// hier ist kein Fehler fürs Lesen — beim Öffnen wird ohnehin nachgeholt.
    pub async fn vorladen(&self, ordner_id: String, anzahl: u32) -> Ergebnis<u32> {
        let (konto_id, pfad) = zerlege(&ordner_id)?;
        let fehlende = self
            .speicher()?
            .ohne_koerper(&ordner_id, anzahl)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;
        if fehlende.is_empty() {
            return Ok(0);
        }
        let anzahl = fehlende.len() as u32;
        // Eigene Verbindung: Bei IMAP liefe sonst das Öffnen einer Mail
        // hinter 25 vorzuladenden an.
        let backend = self.backend_neu(&konto_id)?;
        self.koerper_holen(backend.as_ref(), &pfad, fehlende)
            .await?;
        Ok(anzahl)
    }

    /// Ungelesene Nachrichten je Ordner, nur aus dem eigenen Bestand — ohne
    /// Netz. Für die Zahlen an den Ordnern, nachdem etwas gelesen oder
    /// abgeglichen wurde: Dafür die Ordnerliste neu vom Server zu holen,
    /// hiesse jedes Mal eine neue Anmeldung, und die bremst alles, was
    /// gleichzeitig läuft.
    pub async fn ungelesen_zaehlen(
        &self,
        konto_id: String,
    ) -> Ergebnis<std::collections::HashMap<String, u32>> {
        self.speicher()?
            .ungelesen_je_ordner(&konto_id)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })
    }

    /// Eine Seite Gesprächszeilen. `marke` ist `None` für die erste Seite und
    /// sonst die `weitere_marke` der vorigen. Keine Seitenzahlen: Ein
    /// IMAP-Ordner verändert sich unter der Hand, eine Marke überlebt das.
    /// Die Gesprächsliste — **nur aus der Datenbank**. Wer frische Post
    /// will, ruft vorher `abgleichen`.
    pub async fn threads(
        &self,
        ordner_id: String,
        marke: Option<String>,
        anzahl: u32,
    ) -> Ergebnis<ThreadSeite> {
        let vor_zeitpunkt = match marke.as_deref() {
            Some(wert) => Some(wert.parse::<i64>().map_err(|_| Fehler::NichtGefunden {
                was: format!("Blättermarke „{wert}“"),
            })?),
            None => None,
        };

        let zeilen = self
            .speicher()?
            .threads(&ordner_id, vor_zeitpunkt, anzahl.max(1))
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;

        // Die Marke ist der Zeitpunkt der letzten Zeile. Nur setzen, wenn die
        // Seite voll war — sonst blättert die Oberfläche ins Leere und zeigt
        // einen Mehr-Knopf, hinter dem nichts ist.
        let weitere_marke = (zeilen.len() as u32 >= anzahl.max(1))
            .then(|| {
                zeilen
                    .last()
                    .map(|zeile| zeile.letzte_nachricht_am.to_string())
            })
            .flatten();

        let zeilen = zeilen
            .into_iter()
            .map(|zeile| {
                let gegenueber = self.gegenueber(&ordner_id, &zeile.thread_schluessel)?;
                Ok(ThreadZeile {
                    absenderbild: gegenueber.bild,
                    beteiligte: gegenueber.namen,
                    thread_id: zeile.thread_schluessel,
                    betreff: if zeile.betreff.trim().is_empty() {
                        "(ohne Betreff)".to_owned()
                    } else {
                        zeile.betreff
                    },
                    // Kommt mit dem Textkörper nach.
                    vorschau: String::new(),
                    letzte_nachricht_am: zeile.letzte_nachricht_am,
                    anzahl: zeile.anzahl,
                    ungelesen: zeile.ungelesen,
                    markiert: zeile.markiert,
                    hat_anhang: zeile.hat_anhang,
                    schlummert_bis: zeile.schlummert_bis,
                })
            })
            .collect::<Ergebnis<_>>()?;

        Ok(ThreadSeite {
            zeilen,
            weitere_marke,
        })
    }

    /// Alle Nachrichten eines Gesprächs, älteste zuerst.
    ///
    /// Fehlende Textkörper werden einmal geholt und abgelegt. Das zweite
    /// Öffnen geht damit ohne Netz — und ohne die Wartezeit, die eine Mail
    /// über eine Mobilverbindung sonst jedes Mal kostet.
    pub async fn gespraech(
        &self,
        ordner_id: String,
        thread_id: String,
    ) -> Ergebnis<Vec<NachrichtAnsicht>> {
        let (konto_id, pfad) = zerlege(&ordner_id)?;
        tracing::debug!(%ordner_id, %thread_id, "Gespräch wird geholt");

        // Die eigenen Antworten liegen in „Gesendet“, nicht im geöffneten
        // Ordner. Ohne sie fehlt in jedem Gespräch die Hälfte, und Antworten
        // anderer zitieren Nachrichten, die nirgends stehen. Der Schlüssel
        // eines Gesprächs gilt über Ordner hinweg (`threading::gruppieren`).
        let mut quellen = vec![(ordner_id.clone(), pfad)];
        if let Some(gesendet) = self.postbuch.gesendet(&konto_id)
            && gesendet != ordner_id
        {
            let (_, gesendet_pfad) = zerlege(&gesendet)?;
            quellen.push((gesendet, gesendet_pfad));
        }

        let mut zeilen = Vec::new();
        for (stelle, (quelle, quellpfad)) in quellen.iter().enumerate() {
            let gefunden = self
                .speicher()?
                .nachrichten_im_thread(quelle, &thread_id)
                .map_err(|fehler| Fehler::Speicher {
                    grund: fehler.to_string(),
                })?;

            // Erst sammeln, WAS fehlt, dann holen. Die Sperre auf dem
            // Speicher darf nicht über einen Netzzugriff gehalten werden —
            // sonst steht die ganze Oberfläche, solange ein Server trödelt.
            let fehlende: Vec<(String, String)> = gefunden
                .iter()
                .filter(|zeile| !zeile.koerper_geholt)
                .map(|zeile| (zeile.id.clone(), zeile.server_kennung.clone()))
                .collect();

            if !fehlende.is_empty() {
                let backend = self.backend(&konto_id)?;
                let geholt = self
                    .koerper_holen(backend.as_ref(), quellpfad, fehlende)
                    .await;
                match geholt {
                    Ok(()) => {}
                    // Der geöffnete Ordner muss gehen; „Gesendet“ ist eine
                    // Zugabe und darf das Gespräch nicht verhindern.
                    Err(fehler) if stelle > 0 => {
                        tracing::warn!(%fehler, "Eigene Antworten nicht geholt");
                        continue;
                    }
                    Err(fehler) => return Err(fehler),
                }
            }

            // Noch einmal lesen — jetzt mit Körpern.
            zeilen.extend(
                self.speicher()?
                    .nachrichten_im_thread(quelle, &thread_id)
                    .map_err(|fehler| Fehler::Speicher {
                        grund: fehler.to_string(),
                    })?
                    .into_iter()
                    .filter(|zeile| stelle == 0 || zeile.koerper_geholt),
            );
        }

        // Dieselbe Nachricht in beiden Ordnern (eine Kopie an sich selbst):
        // Die aus dem geöffneten Ordner bleibt, sie steht vorn.
        let mut gesehen = std::collections::HashSet::new();
        zeilen.retain(|zeile| {
            zeile
                .message_id
                .as_ref()
                .is_none_or(|kennung| gesehen.insert(kennung.clone()))
        });
        zeilen.sort_by_key(|zeile| zeile.gesendet_am);

        let speicher = self.speicher()?;
        let eigene_adresse = speicher
            .konto(&konto_id)
            .ok()
            .flatten()
            .map(|konto| konto.adresse.trim().to_lowercase());
        let nach_message_id: std::collections::HashMap<String, String> = zeilen
            .iter()
            .filter_map(|zeile| {
                let kennung = zeile.message_id.as_deref()?;
                Some((threading::saeubere_id(kennung), zeile.id.clone()))
            })
            .collect();

        let mut ansichten = Vec::with_capacity(zeilen.len());
        for zeile in zeilen {
            let anhaenge = speicher
                .anhaenge(&zeile.id)
                .map_err(|fehler| Fehler::Speicher {
                    grund: fehler.to_string(),
                })?;

            // Empfänger stehen nicht in eigenen Spalten, aber in der
            // Rohfassung, die mit dem Körper abgelegt wurde. Fehlt sie, bleibt
            // es beim Absender aus den Kopfzeilen des Abgleichs.
            let rohdaten = speicher
                .rohfassung(&zeile.id)
                .ok()
                .flatten()
                .and_then(|(_, rohdaten)| rohdaten);
            let (von, an, kopie) = rohdaten
                .as_deref()
                .and_then(schreiben::beteiligte)
                .unwrap_or_default();
            let antwort_auf = rohdaten
                .as_deref()
                .and_then(|rohdaten| mail_parser::MessageParser::default().parse(rohdaten))
                .and_then(|nachricht| {
                    nachricht
                        .in_reply_to()
                        .and_then(|liste| liste.iter().next().map(|kennung| kennung.to_string()))
                })
                .and_then(|kennung| nach_message_id.get(&threading::saeubere_id(&kennung)))
                .filter(|bezug| **bezug != zeile.id)
                .cloned();
            // Das HTML frisch aus der Rohfassung: Abgelegt ist es so, wie der
            // Bereiniger es beim Abholen hinterliess. Behebt eine neuere
            // Fassung einen Fehler darin (#11523: Kommentare verschluckten
            // Teile der Mail), gilt das sonst nur für neue Post.
            let html = rohdaten
                .as_deref()
                .and_then(|rohdaten| koerper::zerlegen(rohdaten, &zeile.id))
                .and_then(|zerlegung| zerlegung.html)
                .or(zeile.html);
            let von = von
                .filter(|adresse| !adresse.adresse.is_empty())
                .unwrap_or(Adresse {
                    name: None,
                    adresse: zeile.von_adresse,
                });
            let von_mir = eigene_adresse
                .as_deref()
                .is_some_and(|eigene| von.adresse.trim().eq_ignore_ascii_case(eigene));

            ansichten.push(NachrichtAnsicht {
                id: zeile.id,
                thread_id: thread_id.clone(),
                betreff: zeile.betreff,
                von,
                an,
                kopie,
                blindkopie: Vec::new(),
                gesendet_am: zeile.gesendet_am,
                ungelesen: !zeile.gelesen,
                koerper: koerper::als_koerper(zeile.text, html),
                anhaenge: anhaenge
                    .into_iter()
                    // Inline-Bilder stehen im Text, nicht in der Liste
                    // darunter.
                    .filter(|anhang| !anhang.inline)
                    .map(|anhang| crate::ansicht::AnhangAnsicht {
                        id: anhang.id,
                        dateiname: anhang.dateiname,
                        medientyp: anhang.medientyp,
                        groesse: anhang.groesse as u64,
                        inline: anhang.inline,
                        content_id: anhang.content_id,
                    })
                    .collect(),
                von_mir,
                antwort_auf,
                faltung: None,
            });
        }

        // Verlauf und wiederholte Signaturen — erst, wenn alle da sind: Was
        // ausgeblendet wird, muss im Gespräch nachweislich vorkommen.
        let faltungen = crate::faden::falten(&ansichten);
        for (ansicht, faltung) in ansichten.iter_mut().zip(faltungen) {
            ansicht.faltung = Some(faltung);
        }

        Ok(ansichten)
    }

    /// Belegt eine Schreibmaske vor: Empfänger, Betreff, Zitat, Anhänge.
    ///
    /// Meist antwortet man auf etwas, das man gerade liest; dann liegt die
    /// Rohfassung lokal und es geht nichts ins Netz. Wurde die Nachricht nie
    /// geöffnet, holt der Kern sie hier.
    pub async fn schreibvorlage(
        &self,
        konto_id: String,
        art: Schreibart,
        bezug_nachricht_id: Option<String>,
    ) -> Ergebnis<Schreibvorlage> {
        let konto = self.konto_zeile(&konto_id)?;
        let formatiert = self.schreibweise_lesen(&konto_id)?;
        // Eine HTML-Signatur steht nicht im Text; dann keine Klartext-
        // Signatur zum Einsetzen. Wer „Nur Text“ schreibt, bekommt ihre
        // Textfassung in den Text — die Mail geht dann als reiner Text.
        let html_teil = self.signaturteil(&konto_id, true)?;
        let html_signatur = html_teil.is_some() && formatiert;
        let signatur = match html_teil {
            Some(teil) if !formatiert => schreiben::signaturblock(&teil.textfassung),
            Some(_) => None,
            None => self
                .speicher()?
                .signatur(&konto_id)
                .map_err(speicherfehler)?
                .and_then(|text| schreiben::signaturblock(&text)),
        };
        let Some(nachricht_id) = bezug_nachricht_id.filter(|_| art != Schreibart::Neu) else {
            return Ok(Schreibvorlage {
                signatur,
                html_signatur,
                formatiert,
                ..schreiben::vorlage(art, &konto_id, &konto.adresse, None)
            });
        };
        let kopf = self.bezug_lesen(&konto_id, &nachricht_id).await?;
        Ok(Schreibvorlage {
            signatur,
            html_signatur,
            formatiert,
            ..schreiben::vorlage(art, &konto_id, &konto.adresse, Some((&nachricht_id, &kopf)))
        })
    }

    /// Schickt eine Mail ab und legt die Kopie in „Gesendet".
    ///
    /// Reihenfolge mit Bedacht: **erst senden, dann die Kopie ablegen.**
    /// Scheitert die Kopie, ist die Mail trotzdem unterwegs — und genau das
    /// wird gemeldet, statt den ganzen Vorgang als Fehler auszugeben. Ein
    /// Client, der einen geglückten Versand als Fehlschlag meldet, bringt
    /// Leute dazu, ein zweites Mal zu senden.
    pub async fn senden(&self, auftrag: Sendeauftrag) -> Ergebnis<()> {
        let an = schreiben::adressen_lesen(&auftrag.an)?;
        let kopie = schreiben::adressen_lesen(&auftrag.kopie)?;
        let blindkopie = schreiben::adressen_lesen(&auftrag.blindkopie)?;
        if an.is_empty() && kopie.is_empty() && blindkopie.is_empty() {
            return Err(Fehler::Eingabe {
                grund: "Die Mail hat noch keinen Empfänger.".into(),
            });
        }

        let konto = self.konto_zeile(&auftrag.konto_id)?;

        // Was vom Bezug gebraucht wird: bei Antworten die Kette, beim
        // Weiterleiten die Anhänge. Eine neue Mail hat keinen Bezug.
        let mut bezug_kennung = None;
        let mut kette = Vec::new();
        let mut beilagen = Vec::new();
        if let Some(nachricht_id) = auftrag.bezug_nachricht_id.as_deref() {
            match auftrag.art {
                Schreibart::Antworten | Schreibart::AllenAntworten => {
                    let kopf = self.bezug_lesen(&auftrag.konto_id, nachricht_id).await?;
                    bezug_kennung = kopf.message_id;
                    kette = kopf.references;
                }
                Schreibart::Weiterleiten => {
                    beilagen = schreiben::beilagen(
                        &self
                            .rohfassung_lesen(&auftrag.konto_id, nachricht_id)
                            .await?,
                    );
                }
                Schreibart::Neu => {}
            }
        }
        // Die eigenen Dateien hinter die weitergeleiteten, und die Grenze
        // über alle zusammen: Der Server zählt die ganze Mail, nicht die
        // Herkunft ihrer Anhänge.
        beilagen.extend(schreiben::beilagen_aus_dateien(auftrag.dateien));
        schreiben::groesse_pruefen(&beilagen)?;

        let signatur = self.signaturteil(&auftrag.konto_id, true)?;
        let ausgang = schreiben::Ausgang {
            von_name: konto.absendername.as_deref(),
            von_adresse: &konto.adresse,
            an: &an,
            kopie: &kopie,
            blindkopie: &blindkopie,
            betreff: &auftrag.betreff,
            text: &auftrag.text,
            bezug: bezug_kennung.as_deref(),
            references: &kette,
            beilagen: &beilagen,
            gesendet_am: jetzt_ms(),
            // Ohne Entwurf gibt es keinen Schalter je Mail: Eine HTML-Signatur
            // des Kontos geht mit, wie jede neue Mail sie trägt. Den Text
            // ergänzt die Vorlage dann nicht (`schreibvorlage`) — doppelt
            // steht sie nie.
            signatur: signatur.as_ref(),
            dokument: None,
            bilder: &[],
        };
        self.einliefern(&konto, &ausgang).await
    }
}

impl Kern {
    /// Der zweite Teil von `senden`: die fertige Mail abschicken und die
    /// Kopie ablegen. Auch `entwurf_senden` geht hier durch.
    pub(crate) async fn einliefern(
        &self,
        konto: &KontoZeile,
        ausgang: &schreiben::Ausgang<'_>,
    ) -> Ergebnis<()> {
        let (_, kennung) = schreiben::bauen(ausgang, false);
        self.einliefern_als(konto, ausgang, &kennung).await
    }

    /// Wie `einliefern`, unter einer vorher vergebenen Message-Id — damit
    /// sich die Mail nach einem Absturz in „Gesendet" wiederfinden lässt
    /// (siehe `versand.rs`).
    pub(crate) async fn einliefern_als(
        &self,
        konto: &KontoZeile,
        ausgang: &schreiben::Ausgang<'_>,
        kennung: &str,
    ) -> Ergebnis<()> {
        let jetzt = ausgang.gesendet_am;
        let versand = schreiben::bauen_mit_kennung(ausgang, false, kennung);
        let ablage = schreiben::bauen_mit_kennung(ausgang, true, kennung);

        // Der Umschlag trägt alle — auch die Blindkopie, die im Kopf fehlt.
        let empfaenger: Vec<String> = ausgang
            .an
            .iter()
            .chain(ausgang.kopie.iter())
            .chain(ausgang.blindkopie.iter())
            .map(|adresse| adresse.adresse.clone())
            .collect();

        let backend = self.backend(&konto.id)?;
        backend
            .senden(&versand, &konto.adresse, &empfaenger)
            .await?;
        crate::versand::haken(kennung, crate::versand::Sendestelle::Eingeliefert)?;

        // Gmail und Microsoft legen selbst ab, was über ihren Postausgang
        // geht. Eine zweite Kopie stünde doppelt in „Gesendet".
        if verbindungsdaten_lesen(konto)?.anbieter.is_some() {
            return Ok(());
        }

        // Ab hier ist die Mail weg. Was jetzt noch schiefgeht, darf den
        // Versand nicht nachträglich zum Fehler machen.
        match self
            .gesendet_ablegen(backend.as_ref(), &konto.id, &ablage, jetzt)
            .await
        {
            Ok(ordner) => tracing::debug!(%ordner, "Kopie abgelegt"),
            Err(fehler) => {
                tracing::warn!(%fehler, "Kopie in Gesendet fehlgeschlagen");
                self.hoerer.hoere(crate::ereignis::Ereignis::Stoerung {
                    text: format!(
                        "Die Mail ist unterwegs, aber die Kopie in „Gesendet“ \
                         konnte nicht abgelegt werden: {fehler}"
                    ),
                });
            }
        }

        Ok(())
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Antwortet dem Absender der neuesten Nachricht eines Gesprächs — die
    /// kurze Form von `schreibvorlage` + `senden`.
    pub async fn antworten(
        &self,
        ordner_id: String,
        thread_id: String,
        text: String,
    ) -> Ergebnis<()> {
        let (konto_id, _pfad) = zerlege(&ordner_id)?;
        let neueste = self
            .speicher()?
            .nachrichten_im_thread(&ordner_id, &thread_id)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?
            .pop()
            .ok_or_else(|| Fehler::NichtGefunden {
                was: format!("Gespräch {thread_id}"),
            })?;

        let vorlage = self
            .schreibvorlage(konto_id.clone(), Schreibart::Antworten, Some(neueste.id))
            .await?;
        let liste = |adressen: &[Adresse]| {
            adressen
                .iter()
                .map(|adresse| adresse.adresse.clone())
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.senden(Sendeauftrag {
            konto_id,
            art: Schreibart::Antworten,
            bezug_nachricht_id: vorlage.bezug_nachricht_id,
            an: liste(&vorlage.an),
            kopie: String::new(),
            blindkopie: String::new(),
            betreff: vorlage.betreff,
            text,
            dateien: Vec::new(),
        })
        .await
    }

    /// Der Inhalt eines Anhangs, zum Öffnen oder Speichern.
    pub async fn anhang(&self, anhang_id: String) -> Ergebnis<Anhanginhalt> {
        let nicht_da = || Fehler::NichtGefunden {
            was: format!("Anhang {anhang_id}"),
        };
        let (nachricht_id, stelle) = anhang::kennung_zerlegen(&anhang_id).ok_or_else(nicht_da)?;
        let rohdaten = self.rohfassung_ohne_konto(nachricht_id).await?;
        anhang::an_stelle(&rohdaten, stelle).ok_or_else(nicht_da)
    }

    /// Ein Inline-Bild (`cid:…`) einer Nachricht. Es steckt in der Mail
    /// selbst; es zu zeigen verrät niemandem etwas.
    pub async fn inline_bild(
        &self,
        nachricht_id: String,
        content_id: String,
    ) -> Ergebnis<Anhanginhalt> {
        let rohdaten = self.rohfassung_ohne_konto(&nachricht_id).await?;
        anhang::nach_content_id(&rohdaten, &content_id).ok_or_else(|| Fehler::NichtGefunden {
            was: format!("Bild {content_id}"),
        })
    }

    /// Ein externes Bild. NUR auf ausdrücklichen Wunsch der Person aufrufen
    /// — der Abruf ist eine Lesebestätigung an den Absender. Der Wunsch kann
    /// auch für alle Mails eines Absenders gelten: `Kern::bilderstand`.
    pub async fn fremdes_bild(&self, adresse: String) -> Ergebnis<Anhanginhalt> {
        let (inhalt, medientyp) = mail_proto::bild::holen(&adresse).await?;
        let dateiname =
            anhang::dateiname_sicher(adresse.split(['?', '#']).next().unwrap_or_default());
        Ok(Anhanginhalt {
            dateiname,
            medientyp,
            inhalt,
        })
    }

    pub async fn nachricht(&self, _nachricht_id: String) -> Ergebnis<NachrichtAnsicht> {
        Err(Fehler::offen(
            "Einzelne Nachricht — die Oberfläche holt das Gespräch",
        ))
    }

    /// Setzt ein ganzes Gespräch auf gelesen oder ungelesen.
    pub async fn gelesen_setzen(
        &self,
        ordner_id: String,
        thread_id: String,
        gelesen: bool,
    ) -> Ergebnis<()> {
        self.flagge_setzen(&ordner_id, &thread_id, None, "gelesen", gelesen)
            .await
    }

    /// Setzt einzelne Nachrichten eines Gesprächs auf gelesen oder
    /// ungelesen; die übrigen bleiben, wie sie sind. Für ein offenes
    /// Gespräch, in das gerade Post kommt: Gelesen ist, was auf dem Schirm
    /// stand — nicht, was inzwischen dazukam.
    pub async fn nachrichten_gelesen_setzen(
        &self,
        ordner_id: String,
        thread_id: String,
        nachricht_ids: Vec<String>,
        gelesen: bool,
    ) -> Ergebnis<()> {
        self.flagge_setzen(
            &ordner_id,
            &thread_id,
            Some(&nachricht_ids),
            "gelesen",
            gelesen,
        )
        .await
    }

    pub async fn markieren(
        &self,
        ordner_id: String,
        thread_id: String,
        markiert: bool,
    ) -> Ergebnis<()> {
        self.flagge_setzen(&ordner_id, &thread_id, None, "markiert", markiert)
            .await
    }

    /// Wie viele lokale Änderungen noch auf den Server warten.
    ///
    /// Die Oberfläche kann das anzeigen — „3 Änderungen noch nicht
    /// übertragen" ist ehrlicher als ein Haken, der so tut, als wäre alles
    /// erledigt.
    pub async fn offene_auftraege(&self, konto_id: String) -> Ergebnis<u32> {
        let offen = self
            .speicher()?
            .auftraege(&konto_id, 1000)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;
        Ok(offen.len() as u32)
    }

    /// Arbeitet ab, was lokal passiert ist und noch nicht beim Server ist.
    ///
    /// Scheitert ein Auftrag, wird er gezählt und bleibt liegen — der
    /// nächste Abgleich nimmt ihn wieder mit. Nach `VERSUCHE_MAX`
    /// Fehlversuchen bleibt er endgültig liegen, statt jeden weiteren
    /// Abgleich zu blockieren.
    pub async fn warteschlange_abarbeiten(&self, konto_id: String) -> Ergebnis<u32> {
        let auftraege = self
            .speicher()?
            .auftraege(&konto_id, 100)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;

        if auftraege.is_empty() {
            return Ok(0);
        }

        let backend = self.backend(&konto_id)?;
        let mut erledigt = 0;

        for auftrag in auftraege {
            match self.auftrag_ausfuehren(backend.as_ref(), &auftrag).await {
                Ok(()) => {
                    self.speicher()?
                        .auftrag_erledigt(auftrag.id)
                        .map_err(|fehler| Fehler::Speicher {
                            grund: fehler.to_string(),
                        })?;
                    erledigt += 1;
                }
                Err(fehler) => {
                    tracing::warn!(auftrag = auftrag.id, %fehler, "Auftrag gescheitert");
                    self.speicher()?
                        .auftrag_gescheitert(auftrag.id, &fehler.to_string())
                        .map_err(|fehler| Fehler::Speicher {
                            grund: fehler.to_string(),
                        })?;
                }
            }
        }

        Ok(erledigt)
    }

    /// Legt ein Gespräch ins Archiv.
    pub async fn archivieren(&self, ordner_id: String, thread_id: String) -> Ergebnis<()> {
        self.verschieben(&ordner_id, &thread_id, "archive").await
    }

    /// Wirft ein Gespräch in den Papierkorb.
    ///
    /// Nicht löschen, sondern verschieben: `\Deleted` plus EXPUNGE wäre
    /// endgültig, und ein versehentlicher Griff daneben wäre nicht mehr
    /// zurückzunehmen. Den Papierkorb leert der Benutzer selbst.
    pub async fn loeschen(&self, ordner_id: String, thread_id: String) -> Ergebnis<()> {
        self.verschieben(&ordner_id, &thread_id, "trash").await
    }

    /// Sucht im eigenen Bestand eines Kontos — Betreff, Absender,
    /// Empfänger, Text —, über alle Ordner. Neueste Treffer zuerst, je
    /// Ordner und Gespräch eine Zeile.
    ///
    /// Ohne Netz und schnell genug für jeden Tastendruck. Was nie
    /// abgeglichen wurde, findet sie nicht (`Suchergebnis::nur_lokal`).
    /// Eine leere Eingabe ist kein Fehler, sondern kein Treffer.
    pub async fn suchen(
        &self,
        konto_id: String,
        abfrage: String,
        anzahl: u32,
    ) -> Ergebnis<Suchergebnis> {
        let zeilen = self
            .speicher()?
            .suchen(&konto_id, &abfrage, anzahl.max(1))
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?;

        // Ausschnitte rechnen ohne die Sperre: Das ist Textarbeit, und die
        // Gesprächsliste soll derweil lesen können.
        Ok(Suchergebnis {
            treffer: self.mit_gegenueber(suchtreffer(zeilen, &abfrage))?,
            abfrage,
            nur_lokal: true,
            nicht_durchsucht: Vec::new(),
        })
    }

    /// Sucht auch beim Server — für Mails, die hier nicht liegen: ältere als
    /// der Abgleich holt, und Ordner, die nie geöffnet wurden. Gedacht für
    /// einen ausdrücklichen Griff („Auch auf dem Server suchen“, Enter), nicht
    /// für jeden Tastendruck: Bei IMAP ist das ein Befehl je Ordner.
    ///
    /// Was der Server findet und hier fehlt, wird als Kopfzeilen abgelegt
    /// (wie beim Abgleich, ins Gespräch eingeordnet) und von den ersten zehn
    /// auch der Körper geholt, damit Ausschnitt und Hervorhebung stimmen.
    /// Gezeigt wird alles über die lokale Suche — EINE Trefferliste, in der
    /// die Funde vom Server stehen, auch wo der eigene Index sie nicht trifft.
    ///
    /// `nur_lokal` ist danach `false`. Ordner, die den Suchbefehl abgelehnt
    /// haben (oder deren Bestand sich beim Server geändert hat), stehen in
    /// `nicht_durchsucht`; die übrigen sind trotzdem durchsucht.
    pub async fn suchen_auf_server(
        &self,
        konto_id: String,
        abfrage: String,
        anzahl: u32,
    ) -> Ergebnis<Suchergebnis> {
        let anzahl = anzahl.max(1);
        if abfrage.trim().is_empty() {
            return Ok(Suchergebnis {
                abfrage,
                treffer: Vec::new(),
                nur_lokal: false,
                nicht_durchsucht: Vec::new(),
            });
        }

        // Eigene Verbindung: Eine Suche über alle Ordner dauert, und das
        // Öffnen einer Mail soll nicht hinter ihr anstehen.
        let backend = self.backend_neu(&konto_id)?;
        self.suchen_bei(backend.as_ref(), konto_id, abfrage, anzahl)
            .await
    }

    /// Trägt höchstens `anzahl` Nachrichten in den Suchindex nach, die dort
    /// fehlen, und sagt, wie viele es waren — 0 heisst: fertig.
    ///
    /// Vorweg Empfänger und Absendernamen für die Liste, wo sie aus der Zeit
    /// vor Fassung 11 fehlen — derselbe Anlass, dieselbe Schleife, und so
    /// muss keine Oberfläche davon wissen.
    ///
    /// Für Bestand von vor dem Index: erst Kopfzeilen, dann Empfänger und
    /// Text schon geholter Körper, aus der abgelegten Rohfassung, ohne Netz.
    /// Gedacht für den Hintergrund, in einer Schleife bis 0. Jeder Aufruf
    /// schreibt fest, was er geschafft hat; wird die App mittendrin beendet,
    /// macht der nächste Start beim Rest weiter. Die Sperre auf dem Speicher
    /// wird nur zum Lesen und Schreiben genommen, nicht fürs Zerlegen.
    pub async fn suche_nachtragen(&self, anzahl: u32) -> Ergebnis<u32> {
        let anzahl = anzahl.max(1);
        let speicherfehler = |fehler: mail_store::Speicherfehler| Fehler::Speicher {
            grund: fehler.to_string(),
        };

        let empfaenger = self.empfaenger_nachtragen(anzahl)?;
        if empfaenger > 0 {
            return Ok(empfaenger);
        }

        let kopfzeilen = self
            .speicher()?
            .suche_kopfzeilen_nachtragen(anzahl)
            .map_err(speicherfehler)?;
        if kopfzeilen > 0 {
            return Ok(kopfzeilen as u32);
        }

        let offen = self
            .speicher()?
            .suche_offene_koerper(anzahl)
            .map_err(speicherfehler)?;
        let mut fertig = Vec::with_capacity(offen.len());
        for (nachricht_id, rohdaten) in &offen {
            fertig.push((
                nachricht_id,
                koerper::zerlegen(rohdaten, nachricht_id)
                    .map(|zerlegung| suche::indextext(&zerlegung)),
            ));
        }

        let speicher = self.speicher()?;
        for (nachricht_id, indextext) in &fertig {
            match indextext {
                Some((an, text)) => speicher.suchtext_koerper(nachricht_id, an, text),
                None => speicher.suchtext_ohne_koerper(nachricht_id),
            }
            .map_err(speicherfehler)?;
        }
        Ok(fertig.len() as u32)
    }

    /// Hält das Konto frisch, ohne dass jemand klickt: hört auf die Klingel
    /// des Servers (IMAP IDLE, JMAP-Push) und fragt im Takt nach, wo keine
    /// läutet. Was ankommt, meldet `AbgleichFertig`. Läuft, bis die
    /// `Beobachtung` beendet wird oder fällt — die Plattform entscheidet,
    /// wann (siehe `beobachter`).
    pub async fn beobachten(self: Arc<Self>, konto_id: String) -> Ergebnis<Arc<Beobachtung>> {
        self.konto_zeile(&konto_id)?;
        Ok(Arc::new(beobachter::starten(
            Arc::new(Kernpostamt {
                kern: Arc::downgrade(&self),
                konto_id,
            }),
            beobachter::Takte::default(),
        )))
    }

    /// Holt die neuesten Kopfzeilen eines Ordners und schreibt sie.
    ///
    /// Noch ohne CONDSTORE und ohne Warteschlange — das ist Aufgabe #9864.
    /// Was hier schon richtig ist: Es wird einmal geholt, einmal zugeordnet,
    /// einmal geschrieben, und die Oberfläche erfährt es über ein Ereignis.
    pub async fn abgleichen(&self, ordner_id: String) -> Ergebnis<()> {
        let (konto_id, pfad) = zerlege(&ordner_id)?;
        let sperre = self.abgleich_sperre(&ordner_id)?;
        let _gesperrt = sperre.lock().await;

        self.hoerer
            .hoere(crate::ereignis::Ereignis::AbgleichLaeuft {
                konto_id: konto_id.clone(),
                ordner_id: ordner_id.clone(),
            });

        // ZUERST die Warteschlange, DANN lesen. Andersherum überschreibt
        // der Stand vom Server die lokale Änderung, die noch gar nicht dort
        // angekommen ist — und die als gelesen markierte Mail ist wieder
        // ungelesen.
        if let Err(fehler) = self.warteschlange_abarbeiten(konto_id.clone()).await {
            tracing::warn!(%fehler, "Warteschlange vor dem Abgleich nicht leer");
        }
        if let Err(fehler) = self.entwuerfe_uebertragen(&konto_id, false).await {
            tracing::warn!(%fehler, "Entwürfe vor dem Abgleich nicht übertragen");
        }

        let backend = self.backend(&konto_id)?;

        // Erst fragen, was sich geändert hat. Das kostet bei einem ruhigen
        // Ordner eine kleine Anfrage statt 200 Kopfzeilen. Geht das nicht —
        // kein Stand, anderer Ordner, Server kann es nicht —, dann wie
        // bisher vollständig.
        let (stand, bekannte) = {
            let speicher = self.speicher()?;
            let stand = speicher.ordnerstand(&ordner_id).map_err(speicherfehler)?;
            let bekannte = speicher
                .server_kennungen(&ordner_id)
                .map_err(speicherfehler)?;
            (stand, bekannte)
        };
        let aenderungen = match stand.filter(abgleich::stand_traegt) {
            Some(stand) if !bekannte.is_empty() => {
                backend
                    .aenderungen(&pfad, &abgleich::als_stand(&stand), &bekannte)
                    .await?
            }
            _ => None,
        };

        let angeglichen = match aenderungen {
            Some(aenderungen) => {
                let mut speicher = self.speicher()?;
                abgleich::aenderungen_anwenden(
                    &mut speicher,
                    &konto_id,
                    &ordner_id,
                    aenderungen,
                    jetzt_ms(),
                )
                .map_err(speicherfehler)?
            }
            None => {
                self.voll_abgleichen(&*backend, &konto_id, &ordner_id, &pfad)
                    .await?
            }
        };
        tracing::debug!(%ordner_id, ?angeglichen, "abgeglichen");
        let verschwunden = self
            .speicher()?
            .entwuerfe_nachziehen(&ordner_id)
            .map_err(speicherfehler)?;
        let anzahl = angeglichen.kopfzeilen as u32;
        let geaendert = angeglichen.kopfzeilen > 0
            || angeglichen.flaggen > 0
            || angeglichen.entfernt > 0
            || verschwunden > 0;

        self.hoerer
            .hoere(crate::ereignis::Ereignis::AbgleichFertig {
                konto_id: konto_id.clone(),
                ordner_id: ordner_id.clone(),
                neue: anzahl,
                geaendert,
            });
        self.neue_post_melden(&konto_id, &ordner_id, angeglichen.neu_ungelesen);

        Ok(())
    }
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Kern {
    /// Gleicht „Gesendet“ ab, sofern die Ordnerliste (`ordner`) ihn genannt
    /// hat — daraus kommen die eigenen Antworten eines Gesprächs. Ein
    /// Ordner, den nie jemand öffnet, würde sonst nie abgeglichen.
    /// `false`: Es ist (noch) keiner bekannt.
    ///
    /// Auch für die Apps: Nur der Kern kennt den Ordner, wenn der Server
    /// keine Rolle nennt und er sich allein am Namen erkennen lässt.
    pub async fn gesendet_abgleichen(&self, konto_id: String) -> Ergebnis<bool> {
        let Some(gesendet) = self.postbuch.gesendet(&konto_id) else {
            return Ok(false);
        };
        self.abgleichen(gesendet).await?;
        Ok(true)
    }
}

impl Kern {
    /// Der Weg von `suchen_auf_server` mit einem gegebenen Backend.
    async fn suchen_bei(
        &self,
        backend: &dyn Kontobackend,
        konto_id: String,
        abfrage: String,
        anzahl: u32,
    ) -> Ergebnis<Suchergebnis> {
        let ordner = backend.ordner().await?;
        let pfade: Vec<String> = ordner.iter().map(|ordner| ordner.pfad.clone()).collect();
        let gesucht = backend.suchen(&pfade, &abfrage, anzahl).await?;
        tracing::debug!(
            funde = gesucht.funde.len(),
            abgelehnt = gesucht.abgelehnt.len(),
            "Suche beim Server"
        );

        let mut nicht_durchsucht: Vec<String> = gesucht
            .abgelehnt
            .iter()
            .map(|pfad| format!("{konto_id}/{pfad}"))
            .collect();
        let mut je_ordner: std::collections::BTreeMap<String, Vec<mail_proto::Serverfund>> =
            std::collections::BTreeMap::new();
        for fund in gesucht.funde {
            je_ordner.entry(fund.pfad.clone()).or_default().push(fund);
        }

        let mut gefunden: Vec<String> = Vec::new();
        let mut ohne_koerper: Vec<(String, Vec<(String, String)>)> = Vec::new();
        for (pfad, funde) in je_ordner {
            let ordner_id = format!("{konto_id}/{pfad}");
            let trenner = ordner
                .iter()
                .find(|ordner| ordner.pfad == pfad)
                .map_or('/', |ordner| ordner.trenner);
            // Nicht gleichzeitig mit einem Abgleich desselben Ordners
            // schreiben: Beide ordnen ins Gespräch ein.
            let sperre = self.abgleich_sperre(&ordner_id)?;
            let _gesperrt = sperre.lock().await;
            let mut speicher = self.speicher()?;
            speicher
                .ordner_sichern(&ordner_id, &konto_id, &pfad, trenner)
                .map_err(speicherfehler)?;

            // Eine UID gilt nur zu ihrer UIDVALIDITY. Weicht die gemerkte ab,
            // zeigt jede gespeicherte UID auf etwas anderes — das räumt der
            // nächste Abgleich auf, nicht die Suche. Bis dahin bleibt der
            // Ordner aussen vor.
            if let Some(vom_server) = funde.first().and_then(|fund| fund.uidvalidity) {
                match speicher.uidvalidity(&ordner_id).map_err(speicherfehler)? {
                    Some(gemerkt) if gemerkt != vom_server => {
                        tracing::warn!(%ordner_id, gemerkt, vom_server, "Suche: Ordner erst abgleichen");
                        nicht_durchsucht.push(ordner_id);
                        continue;
                    }
                    Some(_) => {}
                    None => speicher
                        .uidvalidity_merken(&ordner_id, vom_server)
                        .map_err(speicherfehler)?,
                }
            }

            let bekannt: std::collections::HashSet<String> = speicher
                .server_kennungen(&ordner_id)
                .map_err(speicherfehler)?
                .into_iter()
                .collect();
            let mut neu = Vec::new();
            for fund in funde {
                let kennung = fund.kopfzeilen.kennung.clone();
                gefunden.push(format!("{ordner_id}/{kennung}"));
                if !bekannt.contains(&kennung) {
                    neu.push(fund.kopfzeilen);
                }
            }
            if neu.is_empty() {
                continue;
            }
            let neue_kennungen: Vec<(String, String)> = neu
                .iter()
                .map(|kopf| {
                    (
                        format!("{ordner_id}/{}", kopf.kennung),
                        kopf.kennung.clone(),
                    )
                })
                .collect();
            abgleich::einordnen(&mut speicher, &konto_id, &ordner_id, neu, jetzt_ms())
                .map_err(speicherfehler)?;
            ohne_koerper.push((pfad, neue_kennungen));
        }

        // Körper der ersten zehn neuen Funde: ohne ihn kein Ausschnitt, und
        // die Mail stünde ohne Grund in der Liste. Ein Fehler hier kostet
        // nur den Ausschnitt.
        let mut rest = SERVERFUNDE_MIT_KOERPER;
        for (pfad, kennungen) in ohne_koerper {
            if rest == 0 {
                break;
            }
            let kennungen: Vec<(String, String)> = kennungen.into_iter().take(rest).collect();
            rest -= kennungen.len();
            if let Err(fehler) = self.koerper_holen(backend, &pfad, kennungen).await {
                tracing::warn!(%pfad, %fehler, "Suche: Körper der Funde nicht geholt");
            }
        }

        let zeilen = self
            .speicher()?
            .suchen_mit(&konto_id, &abfrage, anzahl, &gefunden)
            .map_err(speicherfehler)?;
        Ok(Suchergebnis {
            treffer: self.mit_gegenueber(suchtreffer(zeilen, &abfrage))?,
            abfrage,
            nur_lokal: false,
            nicht_durchsucht,
        })
    }
}

impl Kern {
    /// Der volle Abgleich: die neuesten 200 Kopfzeilen holen und einordnen.
    ///
    /// Läuft beim ersten Mal, nach einer geänderten UIDVALIDITY und wenn der
    /// Server keine Änderungen nennen kann. Er merkt sich danach den Stand,
    /// damit der nächste Abgleich den kurzen Weg nehmen kann.
    async fn voll_abgleichen(
        &self,
        backend: &dyn mail_proto::Kontobackend,
        konto_id: &str,
        ordner_id: &str,
        pfad: &str,
    ) -> Ergebnis<abgleich::Angeglichen> {
        let seite = backend.kopfzeilen(pfad, None, 200).await?;

        let mut speicher = self.speicher()?;
        speicher
            .ordner_sichern(ordner_id, konto_id, pfad, '/')
            .map_err(speicherfehler)?;

        // Die UIDVALIDITY ZUERST prüfen, vor dem Schreiben.
        //
        // Ändert sie sich, zeigt jede gespeicherte UID auf eine andere
        // Nachricht. Wer dann einfach weiterschreibt, behält alte Betreffs
        // unter neuen Kennungen — die Liste zeigt Nachrichten, die es so nie
        // gab, und die echten fehlen. Genau das ist am 12.11.2026 passiert,
        // nachdem der Testserver neu gestartet wurde.
        let mut neu_aufgebaut = false;
        if let Some(vom_server) = seite.uidvalidity
            && let Some((alt, geloescht)) =
                abgleich::uidvalidity_pruefen(&speicher, ordner_id, vom_server)
                    .map_err(speicherfehler)?
        {
            tracing::warn!(
                %ordner_id, alt, neu = vom_server, geloescht,
                "UIDVALIDITY hat sich geändert — Ordner neu gelesen"
            );
            neu_aufgebaut = true;
            self.hoerer.hoere(crate::ereignis::Ereignis::Stoerung {
                text: format!(
                    "Der Ordner {pfad} wurde auf dem Server neu aufgebaut und \
                     deshalb vollständig neu geladen."
                ),
            });
        }

        // Aufgeräumt wird nur bei einer Seite, die beweisbar vom Server kommt:
        // mit UIDVALIDITY (IMAP) oder `state` (JMAP). Eine leere Antwort aus
        // einer stillschweigend geschlossenen Verbindung hat keines von
        // beiden — und würde sonst den ganzen Ordner lokal leeren.
        let echt = seite
            .stand
            .as_ref()
            .is_some_and(|stand| stand.uidvalidity.is_some() || stand.zustand.is_some());
        let vollstaendig = seite.weiter_ab.is_none() && echt;
        let mut angeglichen = abgleich::seite_anwenden(
            &mut speicher,
            konto_id,
            ordner_id,
            seite.kopfzeilen,
            vollstaendig,
            seite.stand.as_ref(),
            jetzt_ms(),
        )
        .map_err(speicherfehler)?;
        // Neu gelesen heisst nicht neu angekommen: Nach einer neuen
        // UIDVALIDITY ist jede Nachricht unbekannt.
        if neu_aufgebaut {
            angeglichen.neu_ungelesen.clear();
        }
        Ok(angeglichen)
    }
}

impl Kern {
    /// Lokal sofort, beim Server irgendwann.
    ///
    /// Die Reihenfolge ist der Kern der Sache: **erst lokal, dann in die
    /// Warteschlange, dann versuchen.** Die Oberfläche zeigt die Änderung
    /// sofort, und ob der Server gerade erreichbar ist, spielt keine Rolle.
    /// Umgekehrt — erst zum Server, dann lokal — hängt jede Änderung an der
    /// Netzverbindung, und im Zug tut sich nichts.
    ///
    /// `nur`: auf diese Nachrichten des Gesprächs beschränkt; `None` meint
    /// das ganze.
    async fn flagge_setzen(
        &self,
        ordner_id: &str,
        thread_id: &str,
        nur: Option<&[String]>,
        flagge: &str,
        gesetzt: bool,
    ) -> Ergebnis<()> {
        let (konto_id, _pfad) = zerlege(ordner_id)?;

        let nachrichten = {
            let speicher = self.speicher()?;
            let mut nachrichten = speicher
                .nachrichten_im_thread(ordner_id, thread_id)
                .map_err(|fehler| Fehler::Speicher {
                    grund: fehler.to_string(),
                })?;
            if let Some(nur) = nur {
                nachrichten.retain(|nachricht| nur.contains(&nachricht.id));
            }

            for nachricht in &nachrichten {
                match flagge {
                    "gelesen" => {
                        speicher
                            .gelesen_merken(&nachricht.id, gesetzt)
                            .map_err(|fehler| Fehler::Speicher {
                                grund: fehler.to_string(),
                            })?
                    }
                    "markiert" => {
                        speicher
                            .markiert_merken(&nachricht.id, gesetzt)
                            .map_err(|fehler| Fehler::Speicher {
                                grund: fehler.to_string(),
                            })?
                    }
                    andere => {
                        return Err(Fehler::NichtGefunden {
                            was: format!("Flagge {andere}"),
                        });
                    }
                }

                let auftrag = mail_sync::AusstehendeOperation::FlaggeSetzen {
                    nachricht_id: nachricht.id.clone(),
                    flagge: flagge.to_owned(),
                    gesetzt,
                };
                let nutzlast =
                    serde_json::to_string(&auftrag).map_err(|fehler| Fehler::Speicher {
                        grund: format!("Auftrag nicht schreibbar: {fehler}"),
                    })?;
                speicher
                    .auftrag_anlegen(&konto_id, "flagge", &nutzlast)
                    .map_err(|fehler| Fehler::Speicher {
                        grund: fehler.to_string(),
                    })?;
            }

            nachrichten
        };

        if nachrichten.is_empty() {
            return Err(Fehler::NichtGefunden {
                was: format!("Gespräch {thread_id}"),
            });
        }

        // Der Versuch, es gleich loszuwerden. Scheitert er, ist das KEIN
        // Fehler für den Aufrufer: Lokal stimmt alles, und der nächste
        // Abgleich nimmt den Auftrag mit.
        if let Err(fehler) = self.warteschlange_abarbeiten(konto_id).await {
            tracing::debug!(%fehler, "Warteschlange noch nicht leer");
        }

        Ok(())
    }

    /// Verschiebt ein Gespräch in den Ordner mit dieser Rolle.
    ///
    /// Lokal verschwinden die Zeilen sofort — und zwar durch **Löschen**,
    /// nicht durch Umhängen: Im Zielordner bekommt die Nachricht beim Server
    /// eine neue Kennung, und eine selbst ausgedachte wäre beim nächsten
    /// Abgleich eine Nachricht, die es nicht gibt. Der Abgleich des
    /// Zielordners holt sie ordentlich wieder.
    async fn verschieben(&self, ordner_id: &str, thread_id: &str, rolle: &str) -> Ergebnis<()> {
        let (konto_id, _pfad) = zerlege(ordner_id)?;

        // Das Ziel steht beim Server, nicht in der Datenbank — und es muss
        // VOR dem lokalen Löschen feststehen. Sonst sind die Zeilen weg und
        // der Auftrag hat kein Ziel.
        let backend = self.backend(&konto_id)?;
        let ordner = backend.ordner().await?;
        let ziel = ordner_mit_rolle(&ordner, rolle).ok_or_else(|| Fehler::NichtGefunden {
            was: format!("Ordner mit der Rolle „{rolle}“"),
        })?;
        let ziel_id = format!("{konto_id}/{ziel}");

        let betroffene = {
            let speicher = self.speicher()?;
            let nachrichten = speicher
                .nachrichten_im_thread(ordner_id, thread_id)
                .map_err(|fehler| Fehler::Speicher {
                    grund: fehler.to_string(),
                })?;

            for nachricht in &nachrichten {
                let auftrag = mail_sync::AusstehendeOperation::Verschieben {
                    nachricht_id: nachricht.id.clone(),
                    nach_ordner_id: ziel_id.clone(),
                };
                let nutzlast =
                    serde_json::to_string(&auftrag).map_err(|fehler| Fehler::Speicher {
                        grund: format!("Auftrag nicht schreibbar: {fehler}"),
                    })?;
                speicher
                    .auftrag_anlegen(&konto_id, "verschieben", &nutzlast)
                    .map_err(|fehler| Fehler::Speicher {
                        grund: fehler.to_string(),
                    })?;
                speicher
                    .nachricht_vergessen(&nachricht.id)
                    .map_err(|fehler| Fehler::Speicher {
                        grund: fehler.to_string(),
                    })?;
            }

            nachrichten.len()
        };

        if betroffene == 0 {
            return Err(Fehler::NichtGefunden {
                was: format!("Gespräch {thread_id}"),
            });
        }

        if let Err(fehler) = self.warteschlange_abarbeiten(konto_id).await {
            tracing::debug!(%fehler, "Warteschlange noch nicht leer");
        }

        Ok(())
    }

    async fn auftrag_ausfuehren(
        &self,
        backend: &dyn Kontobackend,
        auftrag: &mail_store::Auftrag,
    ) -> Ergebnis<()> {
        let operation: mail_sync::AusstehendeOperation =
            serde_json::from_str(&auftrag.nutzlast_json).map_err(|fehler| Fehler::Speicher {
                grund: format!("Auftrag unlesbar: {fehler}"),
            })?;

        match operation {
            mail_sync::AusstehendeOperation::FlaggeSetzen {
                nachricht_id,
                flagge,
                gesetzt,
            } => {
                let (ordner_id, kennung) = kennung_zerlegen(&nachricht_id)?;
                let (_konto, pfad) = zerlege(&ordner_id)?;
                let flagge = match flagge.as_str() {
                    "gelesen" => mail_proto::Flagge::Gelesen,
                    "markiert" => mail_proto::Flagge::Markiert,
                    andere => mail_proto::Flagge::Eigen(andere.to_owned()),
                };

                let (setzen, loeschen): (&[mail_proto::Flagge], &[mail_proto::Flagge]) = if gesetzt
                {
                    (std::slice::from_ref(&flagge), &[])
                } else {
                    (&[], std::slice::from_ref(&flagge))
                };

                backend
                    .flaggen_setzen(&pfad, &kennung, setzen, loeschen)
                    .await?;
                Ok(())
            }
            mail_sync::AusstehendeOperation::Verschieben {
                nachricht_id,
                nach_ordner_id,
            } => {
                let (ordner_id, kennung) = kennung_zerlegen(&nachricht_id)?;
                let (_konto, von) = zerlege(&ordner_id)?;
                let (_konto, nach) = zerlege(&nach_ordner_id)?;
                backend.verschieben(&von, &kennung, &nach).await?;
                Ok(())
            }
            mail_sync::AusstehendeOperation::Zurueckholen {
                message_id,
                von_ordner_id,
                nach_ordner_id,
                ungelesen,
                schluesselwort_weg,
            } => {
                crate::ziehen::zurueckholen(
                    backend,
                    &message_id,
                    &von_ordner_id,
                    &nach_ordner_id,
                    ungelesen,
                    schluesselwort_weg.as_deref(),
                )
                .await
            }
            andere => Err(Fehler::NochNichtGebaut {
                was: format!("Auftragsart {andere:?}"),
            }),
        }
    }

    /// Legt die Kopie in den Gesendet-Ordner.
    ///
    /// Der Ordner wird über seine ROLLE gesucht, nicht über den Namen: Er
    /// heisst je nach Anbieter und Spracheinstellung „Sent", „Gesendet",
    /// „Sent Items" oder „[Gmail]/Gesendet".
    async fn gesendet_ablegen(
        &self,
        backend: &dyn Kontobackend,
        konto_id: &str,
        rohdaten: &[u8],
        jetzt: i64,
    ) -> Ergebnis<String> {
        let ordner = backend.ordner().await?;
        let ziel = match gesendet_finden(&ordner) {
            Some(ziel) => ziel,
            // Ohne Kopie beim Server wüsste nach einem Absturz niemand, ob
            // die Mail draussen ist (Bug #1851, `versand.rs`).
            None => {
                let ziel = backend.gesendet_ordner_anlegen().await.map_err(|fehler| {
                    tracing::warn!(%fehler, "Gesendet-Ordner nicht anlegbar");
                    Fehler::NichtGefunden {
                        was: format!("Gesendet-Ordner in Konto {konto_id}"),
                    }
                })?;
                tracing::info!(pfad = %ziel, "Gesendet-Ordner angelegt");
                ziel
            }
        };

        // Mit dem Zeitpunkt des Sendens, nicht dem des Ablegens — und als
        // gelesen, denn man hat sie ja selbst geschrieben.
        backend
            .anhaengen(&ziel, rohdaten, jetzt, &[mail_proto::Flagge::Gelesen])
            .await?;

        Ok(ziel)
    }
}

/// Was NICHT über die Grenze geht. Eigener Block ohne `uniffi::export`:
/// Das Attribut nimmt jede Methode seines Blocks mit, unabhängig von der
/// Sichtbarkeit, und scheitert dann an Rückgabetypen, die es in Swift und
/// Kotlin nicht gibt.
impl Kern {
    /// Die Verbindungsdaten eines Kontos, Geheimnis inklusive. Nur für den
    /// Kern selbst — über die FFI-Grenze geht das nicht hinaus.
    ///
    /// Noch ruft es nur der Test; der erste Aufrufer im Betrieb ist die
    /// IMAP-Anbindung (Aufgabe #9863).
    #[allow(dead_code)]
    pub(crate) fn zugang(&self, konto_id: &str) -> Ergebnis<(Verbindungsdaten, String)> {
        let zeile = self
            .speicher()?
            .konto(konto_id)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?
            .ok_or_else(|| Fehler::NichtGefunden {
                was: format!("Konto {konto_id}"),
            })?;

        let rohdaten = zeile.zugang_json.ok_or_else(|| Fehler::NichtGefunden {
            was: format!("Verbindungsdaten für {konto_id}"),
        })?;
        let verbindung: Verbindungsdaten =
            serde_json::from_str(&rohdaten).map_err(|fehler| Fehler::Speicher {
                grund: format!("Verbindungsdaten unlesbar: {fehler}"),
            })?;

        let kennung = zeile
            .tresor_kennung
            .unwrap_or_else(|| tresor_kennung(konto_id));
        let geheimnis = self
            .tresor
            .lies(kennung)?
            .ok_or(Fehler::AnmeldungAbgelehnt {
                grund: "kein Geheimnis im Tresor — Konto neu anmelden".into(),
            })?;

        Ok((verbindung, geheimnis))
    }

    /// Baut das Protokoll-Backend für ein Konto. Jeder Aufruf baut ein
    /// neues — die Wiederverwendung der Verbindung steckt im Backend selbst,
    /// und eine Verbindungsverwaltung über Kontogrenzen hinweg gehört in den
    /// Abgleich (#9864), nicht hierher.
    /// Holt Rohfassungen vom Server und legt Körper und Anhänge ab.
    ///
    /// Die Sperre auf dem Speicher wird nur fürs Schreiben genommen, nie über
    /// einen Netzzugriff gehalten — sonst steht die ganze Oberfläche, solange
    /// ein Server trödelt. Zweimal dieselbe Nachricht zu holen (Öffnen und
    /// Vorladen gleichzeitig) schadet nicht: Beide Schreibvorgänge ersetzen.
    pub(crate) async fn koerper_holen(
        &self,
        backend: &dyn Kontobackend,
        pfad: &str,
        fehlende: Vec<(String, String)>,
    ) -> Ergebnis<()> {
        tracing::debug!(anzahl = fehlende.len(), "Körper fehlen");
        for (nachricht_id, kennung) in fehlende {
            tracing::debug!(%kennung, "Rohfassung wird geholt");
            let rohdaten = backend.rohfassung(pfad, &kennung).await?;
            tracing::debug!(%kennung, bytes = rohdaten.len(), "Rohfassung da");
            let Some(zerlegung) = koerper::zerlegen(&rohdaten, &nachricht_id) else {
                tracing::warn!(%nachricht_id, "Rohfassung nicht zerlegbar");
                continue;
            };

            let mut speicher = self.speicher()?;
            speicher
                .koerper_schreiben(
                    &nachricht_id,
                    zerlegung.text.as_deref(),
                    zerlegung.html.as_deref(),
                    &rohdaten,
                )
                .map_err(|fehler| Fehler::Speicher {
                    grund: fehler.to_string(),
                })?;
            let (an, text) = suche::indextext(&zerlegung);
            speicher
                .suchtext_koerper(&nachricht_id, &an, &text)
                .map_err(|fehler| Fehler::Speicher {
                    grund: fehler.to_string(),
                })?;
            speicher
                .anhaenge_schreiben(
                    &nachricht_id,
                    &zerlegung
                        .anhaenge
                        .iter()
                        .map(|anhang| mail_store::Anhangzeile {
                            id: anhang.id.clone(),
                            dateiname: anhang.dateiname.clone(),
                            medientyp: anhang.medientyp.clone(),
                            groesse: anhang.groesse as u32,
                            content_id: anhang.content_id.clone(),
                            inline: anhang.inline,
                        })
                        .collect::<Vec<_>>(),
                )
                .map_err(|fehler| Fehler::Speicher {
                    grund: fehler.to_string(),
                })?;
        }
        Ok(())
    }

    /// Das gemerkte Backend des Kontos, beim ersten Mal gebaut.
    pub(crate) fn backend(&self, konto_id: &str) -> Ergebnis<Arc<dyn Kontobackend>> {
        if let Some(backend) = self.gemerkte_backends()?.get(konto_id) {
            return Ok(backend.clone());
        }
        // Außerhalb der Sperre bauen: Das liest den Tresor, und der kann
        // dauern. Bauen zwei gleichzeitig, gewinnt das erste; das zweite ist
        // nur eine überzählige Verbindung, kein Fehler.
        let neu: Arc<dyn Kontobackend> = Arc::from(self.backend_neu(konto_id)?);
        Ok(self
            .gemerkte_backends()?
            .entry(konto_id.to_owned())
            .or_insert(neu)
            .clone())
    }

    /// Ein frisches Backend mit eigener Verbindung, nicht gemerkt. Für
    /// Prüfungen und für lange Arbeit im Hintergrund, die das gemerkte nicht
    /// blockieren soll (IMAP arbeitet auf einer Verbindung eins nach dem
    /// anderen ab).
    pub(crate) fn backend_neu(&self, konto_id: &str) -> Ergebnis<Box<dyn Kontobackend>> {
        let zeile = self.konto_zeile(konto_id)?;
        let protokoll = Protokoll::aus_text(&zeile.protokoll);
        let verbindung = verbindungsdaten_lesen(&zeile)?;
        if verbindung.anbieter.is_some() {
            // Kein Geheimnis mitgeben: Im Tresor steht das Refresh-Token, und
            // das hat beim Mailserver nichts verloren.
            let quelle = self.tokenquelle(konto_id);
            return Ok(backend_bauen(
                protokoll,
                &verbindung,
                String::new(),
                Some(quelle),
            ));
        }
        let (verbindung, geheimnis) = self.zugang(konto_id)?;
        Ok(backend_bauen(protokoll, &verbindung, geheimnis, None))
    }

    /// Das gemerkte Backend verwerfen — nach jeder Änderung an Server,
    /// Anmeldung oder Passwort, sonst arbeitet es mit dem alten Zugang weiter.
    pub(crate) fn backend_vergessen(&self, konto_id: &str) {
        if let Ok(mut backends) = self.gemerkte_backends() {
            backends.remove(konto_id);
        }
    }

    pub(crate) fn abgleich_sperre(&self, ordner_id: &str) -> Ergebnis<Arc<tokio::sync::Mutex<()>>> {
        let mut sperren = self.abgleich_sperren.lock().map_err(|_| Fehler::Speicher {
            grund: "Sperre der Abgleiche vergiftet".into(),
        })?;
        Ok(sperren.entry(ordner_id.to_owned()).or_default().clone())
    }

    pub(crate) fn gemerkte_backends(
        &self,
    ) -> Ergebnis<MutexGuard<'_, HashMap<String, Arc<dyn Kontobackend>>>> {
        self.backends.lock().map_err(|_| Fehler::Speicher {
            grund: "Sperre der Verbindungen vergiftet".into(),
        })
    }

    pub(crate) fn speicher(&self) -> Ergebnis<MutexGuard<'_, Speicher>> {
        // Eine vergiftete Sperre heisst: ein anderer Thread ist WÄHREND eines
        // Schreibvorgangs gestorben. Weiterarbeiten wäre Arbeiten auf einem
        // Stand, von dem niemand weiss, wie halb er ist.
        self.speicher.lock().map_err(|_| Fehler::Speicher {
            grund: "Sperre vergiftet — ein voriger Zugriff ist abgebrochen".into(),
        })
    }

    pub(crate) fn konto_zeile(&self, konto_id: &str) -> Ergebnis<KontoZeile> {
        self.speicher()?
            .konto(konto_id)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?
            .ok_or_else(|| Fehler::NichtGefunden {
                was: format!("Konto {konto_id}"),
            })
    }

    /// Die Rohfassung einer Nachricht DIESES Kontos. Eine Nachricht aus
    /// einem anderen Konto gilt als nicht gefunden: Sonst ginge eine
    /// Weiterleitung mit fremden Anhängen von der falschen Adresse raus.
    pub(crate) async fn rohfassung_lesen(
        &self,
        konto_id: &str,
        nachricht_id: &str,
    ) -> Ergebnis<Vec<u8>> {
        self.rohfassung_sichern(Some(konto_id), nachricht_id).await
    }

    /// Die Rohfassung einer Nachricht, gleich aus welchem Konto. Nur zum
    /// Lesen — beim Senden gilt `rohfassung_lesen` mit Kontoprüfung.
    async fn rohfassung_ohne_konto(&self, nachricht_id: &str) -> Ergebnis<Vec<u8>> {
        self.rohfassung_sichern(None, nachricht_id).await
    }

    /// Aus dem Bestand, und wenn sie dort fehlt, vom Server — samt Ablage,
    /// wie beim Öffnen. Wer aus der Liste heraus antwortet, hat die Mail
    /// nie geöffnet; das ist kein Fehler der Person.
    async fn rohfassung_sichern(
        &self,
        nur_konto: Option<&str>,
        nachricht_id: &str,
    ) -> Ergebnis<Vec<u8>> {
        let (eigentuemer, rohdaten) = self.rohfassung_im_bestand(nachricht_id)?;
        // Vor dem Holen prüfen: Für eine fremde Nachricht geht nichts ins Netz.
        if nur_konto.is_some_and(|konto_id| konto_id != eigentuemer) {
            return Err(Fehler::NichtGefunden {
                was: format!("Nachricht {nachricht_id}"),
            });
        }
        if let Some(rohdaten) = rohdaten {
            return Ok(rohdaten);
        }

        let (ordner_id, kennung) = kennung_zerlegen(nachricht_id)?;
        let (_, pfad) = zerlege(&ordner_id)?;
        let backend = self.backend(&eigentuemer)?;
        self.koerper_holen(
            backend.as_ref(),
            &pfad,
            vec![(nachricht_id.to_owned(), kennung)],
        )
        .await?;
        self.rohfassung_im_bestand(nachricht_id)?
            .1
            .ok_or_else(|| Fehler::NichtGefunden {
                was: format!("Inhalt von {nachricht_id}"),
            })
    }

    /// Konto und, falls schon geholt, Rohfassung einer Nachricht.
    fn rohfassung_im_bestand(&self, nachricht_id: &str) -> Ergebnis<(String, Option<Vec<u8>>)> {
        self.speicher()?
            .rohfassung(nachricht_id)
            .map_err(|fehler| Fehler::Speicher {
                grund: fehler.to_string(),
            })?
            .ok_or_else(|| Fehler::NichtGefunden {
                was: format!("Nachricht {nachricht_id}"),
            })
    }

    pub(crate) async fn bezug_lesen(
        &self,
        konto_id: &str,
        nachricht_id: &str,
    ) -> Ergebnis<schreiben::Kopf> {
        let rohdaten = self.rohfassung_lesen(konto_id, nachricht_id).await?;
        let mut kopf =
            schreiben::kopf_lesen(&rohdaten, nachricht_id).ok_or_else(|| Fehler::Speicher {
                grund: format!("Nachricht {nachricht_id} ist nicht zerlegbar"),
            })?;
        // Ohne `Date:` stünde im Zitat „Am 01.01.1970“. Dann das Datum, das
        // auch die Liste und die Leseansicht zeigen: der Eingang beim
        // Server (#11537).
        if kopf.gesendet_am <= 0
            && let Some(am) = self
                .speicher()?
                .gesendet_am(nachricht_id)
                .map_err(speicherfehler)?
        {
            kopf.gesendet_am = am;
        }
        Ok(kopf)
    }
}

/// So viele neue Funde der Serversuche bekommen ihren Körper gleich mit.
const SERVERFUNDE_MIT_KOERPER: usize = 10;

/// Suchzeilen des Speichers als Treffer der Oberfläche: Betreff und
/// Ausschnitt mit Hervorhebung der gesuchten Wörter.
fn suchtreffer(zeilen: Vec<mail_store::Suchzeile>, abfrage: &str) -> Vec<Suchtreffer> {
    let woerter = suche::woerter(abfrage);
    zeilen
        .into_iter()
        .map(|zeile| {
            let text = match (zeile.text, zeile.html) {
                (Some(text), _) if !text.trim().is_empty() => Some(text),
                (_, Some(html)) => Some(koerper::text_aus_html(&html)),
                (text, None) => text,
            };
            let ausschnitt = text
                .map(|text| suche::ausschnitt(&text, &woerter))
                .unwrap_or_default();
            let betreff = if zeile.betreff.trim().is_empty() {
                "(ohne Betreff)".to_owned()
            } else {
                zeile.betreff
            };
            Suchtreffer {
                ordner_id: zeile.ordner_id,
                ordner_pfad: zeile.ordner_pfad,
                betreff: suche::stuecke(&betreff, &woerter),
                zeile: ThreadZeile {
                    thread_id: zeile.thread_schluessel,
                    betreff,
                    // Beides setzt `Kern::mit_gegenueber`.
                    beteiligte: Vec::new(),
                    absenderbild: None,
                    vorschau: ausschnitt
                        .iter()
                        .map(|stueck| stueck.text.as_str())
                        .collect(),
                    letzte_nachricht_am: zeile.letzte_nachricht_am,
                    anzahl: zeile.anzahl,
                    ungelesen: zeile.ungelesen,
                    markiert: zeile.markiert,
                    hat_anhang: zeile.hat_anhang,
                    schlummert_bis: None,
                },
                ausschnitt,
            }
        })
        .collect()
}

pub(crate) fn speicherfehler(fehler: mail_store::Speicherfehler) -> Fehler {
    Fehler::Speicher {
        grund: fehler.to_string(),
    }
}

/// Baut das Protokoll-Backend aus Verbindungsdaten und Geheimnis. Jeder
/// Aufruf baut ein neues — die Wiederverwendung der Verbindung steckt im
/// Backend selbst.
fn backend_bauen(
    protokoll: Protokoll,
    verbindung: &Verbindungsdaten,
    geheimnis: String,
    quelle: Option<Arc<dyn mail_proto::Tokenquelle>>,
) -> Box<dyn Kontobackend> {
    let verschluesselung = match verbindung.verschluesselung {
        crate::konto::Verschluesselung::Tls => mail_proto::Verschluesselung::Tls,
        crate::konto::Verschluesselung::Starttls => mail_proto::Verschluesselung::Starttls,
    };

    let smtp_port = verbindung.smtp_port.unwrap_or(465);
    let zugang = Zugang {
        host: verbindung.host.clone(),
        port: verbindung.port,
        benutzer: verbindung.benutzer.clone(),
        geheimnis,
        verschluesselung,
        anmeldeart: match verbindung.anmeldeart {
            crate::konto::Anmeldeart::Passwort => mail_proto::Anmeldeart::Passwort,
            crate::konto::Anmeldeart::XOauth2 => mail_proto::Anmeldeart::XOauth2,
        },
        senden: Some(mail_proto::Sendeziel {
            host: verbindung
                .smtp_host
                .clone()
                .unwrap_or_else(|| verbindung.host.clone()),
            port: smtp_port,
            // 465 ist implizites TLS, 587 STARTTLS (RFC 8314). Bietet der
            // Server auf 587 kein STARTTLS an, ist das ein Fehler — einen
            // Rückfall auf Klartext gibt es nicht.
            verschluesselung: if smtp_port == 587 {
                mail_proto::Verschluesselung::Starttls
            } else {
                mail_proto::Verschluesselung::Tls
            },
        }),
    };

    match protokoll {
        Protokoll::Imap => {
            // Der ungeprüfte Weg existiert nur mit `test-support` und
            // steht deshalb hier als cfg, nicht als Feld am Konto: Ein
            // Feld landete irgendwann als Haken in der Oberfläche.
            #[cfg(feature = "test-support")]
            let backend = mail_proto::imap::ImapBackend::neu_ungeprueft(zugang);
            #[cfg(not(feature = "test-support"))]
            let backend = mail_proto::imap::ImapBackend::neu(zugang);
            Box::new(match quelle {
                Some(quelle) => backend.mit_tokenquelle(quelle),
                None => backend,
            })
        }
        Protokoll::Jmap => Box::new(mail_proto::jmap::JmapBackend::neu(
            // Ohne eigene Sitzungsadresse der Host selbst — JMAP findet
            // den Rest über `/.well-known/jmap`.
            verbindung
                .jmap_sitzung
                .clone()
                .unwrap_or_else(|| jmap_basis(&verbindung.host, verbindung.port)),
            verbindung.benutzer.clone(),
            zugang.geheimnis,
        )),
    }
}

/// Ohne eigene Sitzungsadresse: der Server selbst, mit Port nur, wenn er
/// nicht der übliche ist. Ein Port 0 (alte Konten ohne Angabe) zählt als 443.
fn jmap_basis(host: &str, port: u16) -> String {
    match port {
        0 | 443 => format!("https://{host}"),
        port => format!("https://{host}:{port}"),
    }
}

pub(crate) fn verbindungsdaten_lesen(zeile: &KontoZeile) -> Ergebnis<Verbindungsdaten> {
    let rohdaten = zeile
        .zugang_json
        .as_deref()
        .ok_or_else(|| Fehler::NichtGefunden {
            was: format!("Verbindungsdaten für {}", zeile.id),
        })?;
    serde_json::from_str(rohdaten).map_err(|fehler| Fehler::Speicher {
        grund: format!("Verbindungsdaten unlesbar: {fehler}"),
    })
}

fn als_ansicht(zeile: KontoZeile) -> KontoAnsicht {
    KontoAnsicht {
        id: zeile.id,
        beschriftung: zeile.beschriftung,
        adresse: zeile.adresse,
        absendername: zeile.absendername,
        gesundheit: match zeile.gesundheit.as_deref() {
            Some("gut") => Gesundheit::Gut,
            Some(ANMELDUNG_NOETIG) => Gesundheit::AnmeldungNoetig {
                grund: ANMELDUNG_NOETIG_TEXT.to_owned(),
            },
            Some(grund) => Gesundheit::Kaputt {
                grund: grund.to_owned(),
            },
            // Noch nie verbunden — das ist kein Fehler, und die Oberfläche
            // soll dafür kein rotes Zeichen setzen.
            None => Gesundheit::Unbekannt,
        },
        // Kommt aus dem Abgleich, Aufgabe #9864.
        ungelesen: 0,
    }
}

/// `<konto-id>/<pfad>` wieder auseinandernehmen.
///
/// Die Kontokennung ist eine UUID und enthält keinen Schrägstrich; ein
/// Ordnerpfad darf einen enthalten. Deshalb wird beim ERSTEN getrennt und
/// nicht beim letzten.
pub(crate) fn zerlege(ordner_id: &str) -> Ergebnis<(String, String)> {
    ordner_id
        .split_once('/')
        .map(|(konto, pfad)| (konto.to_owned(), pfad.to_owned()))
        .ok_or_else(|| Fehler::NichtGefunden {
            was: format!("Ordnerkennung „{ordner_id}“ ohne Konto"),
        })
}

/// `<konto>/<pfad>/<kennung>` → (`<konto>/<pfad>`, kennung).
///
/// Von RECHTS trennen: Der Ordnerpfad darf Schrägstriche enthalten, die
/// Serverkennung nicht — weder eine IMAP-UID noch eine JMAP-Id.
pub(crate) fn kennung_zerlegen(nachricht_id: &str) -> Ergebnis<(String, String)> {
    nachricht_id
        .rsplit_once('/')
        .map(|(ordner_id, kennung)| (ordner_id.to_owned(), kennung.to_owned()))
        .ok_or_else(|| Fehler::NichtGefunden {
            was: format!("Nachrichtenkennung „{nachricht_id}“"),
        })
}

pub(crate) fn jetzt_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|dauer| dauer.as_millis() as i64)
        .unwrap_or(0)
}

/// Die Namen, unter denen ein Ordner mit dieser Rolle sonst noch auftaucht.
///
/// Nur der Rückfall. Die Rolle (SPECIAL-USE, RFC 6154) ist die verlässliche
/// Antwort — aber längst nicht jeder Server gibt sie heraus. Die Liste ist
/// bewusst fest und kein „enthält sent": Ein Ordner „Rechnungen gesendet
/// 2024" ist nicht der Postausgang.
fn namen_fuer(rolle: &str) -> &'static [&'static str] {
    match rolle {
        "sent" => &[
            "sent",
            "gesendet",
            "sent items",
            "sent messages",
            "gesendete elemente",
            "gesendete objekte",
        ],
        "trash" => &[
            "trash",
            "papierkorb",
            "deleted items",
            "deleted messages",
            "geloeschte elemente",
            "gelöschte elemente",
        ],
        "archive" => &["archive", "archiv", "archives"],
        "drafts" => &["drafts", "entwürfe", "entwuerfe"],
        "junk" => &["junk", "spam", "junk mail", "junk e-mail"],
        _ => &[],
    }
}

/// Sucht einen Ordner mit dieser Rolle — erst über die Rolle, dann über den
/// Namen.
pub(crate) fn ordner_mit_rolle(ordner: &[mail_proto::Ordner], rolle: &str) -> Option<String> {
    if let Some(ueber_rolle) = ordner
        .iter()
        .find(|eintrag| eintrag.rolle.as_deref() == Some(rolle))
    {
        return Some(ueber_rolle.pfad.clone());
    }

    let namen = namen_fuer(rolle);
    ordner
        .iter()
        .find(|eintrag| {
            let voll = eintrag.pfad.to_lowercase();
            // Auch den letzten Pfadteil prüfen: „INBOX.Gesendet" heisst in
            // der Liste so, der Ordner aber „Gesendet".
            let letzter = voll
                .rsplit(|zeichen| zeichen == '/' || zeichen == '.')
                .next()
                .unwrap_or(&voll)
                .to_owned();
            namen.contains(&voll.as_str())
                || namen.contains(&letzter.as_str())
                || namen.contains(&eintrag.name.to_lowercase().as_str())
        })
        // Gmail hat kein Archiv: Archivieren heisst dort, dass die Mail nur
        // noch unter „Alle Nachrichten" (\All) steht.
        .or_else(|| {
            ordner
                .iter()
                .find(|eintrag| rolle == "archive" && eintrag.rolle.as_deref() == Some("all"))
        })
        .map(|eintrag| eintrag.pfad.clone())
}

fn gesendet_finden(ordner: &[mail_proto::Ordner]) -> Option<String> {
    ordner_mit_rolle(ordner, "sent")
}

/// Die Rolle kommt aus SPECIAL-USE, nicht aus dem Namen — mit INBOX als
/// einziger Ausnahme, denn die ist in RFC 3501 namentlich festgelegt.
pub(crate) fn rolle(ordner: &mail_proto::Ordner) -> Ordnerrolle {
    if ordner.pfad.eq_ignore_ascii_case("INBOX") {
        return Ordnerrolle::Eingang;
    }

    match ordner.rolle.as_deref() {
        // Bei JMAP ist der Pfad eine Mailbox-Id; der Eingang erkennt sich
        // dort nur an der Rolle.
        Some("inbox") => Ordnerrolle::Eingang,
        Some("sent") => Ordnerrolle::Gesendet,
        Some("drafts") => Ordnerrolle::Entwuerfe,
        Some("trash") => Ordnerrolle::Papierkorb,
        Some("junk") => Ordnerrolle::Spam,
        Some("archive") => Ordnerrolle::Archiv,
        _ => Ordnerrolle::Sonstiger,
    }
}

/// Der Weg des Beobachters in den Kern. Hält den Kern nur schwach: Ist er
/// weg, endet der Beobachter, statt ihn am Leben zu halten.
struct Kernpostamt {
    kern: std::sync::Weak<Kern>,
    konto_id: String,
}

impl Kernpostamt {
    fn kern(&self) -> Ergebnis<Arc<Kern>> {
        self.kern
            .upgrade()
            .ok_or_else(|| Fehler::NichtGefunden { was: "Kern".into() })
    }
}

#[async_trait::async_trait]
impl beobachter::Postamt for Kernpostamt {
    fn lebt(&self) -> bool {
        self.kern.strong_count() > 0
    }

    async fn eingang(&self) -> Ergebnis<(String, String)> {
        let ordner = self.kern()?.ordner(self.konto_id.clone()).await?;
        ordner
            .iter()
            .find(|o| o.rolle == Ordnerrolle::Eingang)
            .or_else(|| ordner.iter().find(|o| o.pfad.eq_ignore_ascii_case("INBOX")))
            .map(|o| (o.id.clone(), o.pfad.clone()))
            .ok_or_else(|| Fehler::NichtGefunden {
                was: "Eingang".into(),
            })
    }

    async fn klingel(&self, pfad: &str) -> Ergebnis<Option<Box<dyn mail_proto::Klingel>>> {
        let backend = self.kern()?.backend(&self.konto_id)?;
        Ok(backend.klingel(pfad).await?)
    }

    async fn abgleichen(&self, ordner_id: &str) -> Ergebnis<()> {
        let kern = self.kern()?;
        // Bei jedem Takt auch der Wecker: ohne Netz, solange nichts fällig
        // ist. Scheitert er, darf das den Abgleich nicht aufhalten.
        if let Err(fehler) = kern.schlummer_wecken(self.konto_id.clone()).await {
            tracing::debug!(%fehler, "Schlummer-Wecker");
        }
        kern.abgleichen(ordner_id.to_owned()).await
    }

    fn abgeglichene_ordner(&self) -> Ergebnis<Vec<String>> {
        let kern = self.kern()?;
        let mut ordner = kern
            .speicher()?
            .abgeglichene_ordner(&self.konto_id)
            .map_err(speicherfehler)?;
        // „Gesendet“ gehört dazu, auch wenn ihn nie jemand geöffnet hat:
        // Sonst fehlen in jedem Gespräch die eigenen Antworten.
        if let Some(gesendet) = kern.postbuch.gesendet(&self.konto_id)
            && !ordner.contains(&gesendet)
        {
            ordner.push(gesendet);
        }
        Ok(ordner)
    }
}

#[cfg(feature = "test-support")]
impl Kern {
    /// Wie `beobachten`, mit eigenen Takten — für Tests, die nicht Minuten
    /// warten wollen oder den Weg ohne Klingel prüfen.
    pub async fn beobachten_mit(
        self: Arc<Self>,
        konto_id: String,
        takt: std::time::Duration,
        push: bool,
    ) -> Ergebnis<Arc<Beobachtung>> {
        self.konto_zeile(&konto_id)?;
        Ok(Arc::new(beobachter::starten(
            Arc::new(Kernpostamt {
                kern: Arc::downgrade(&self),
                konto_id,
            }),
            beobachter::Takte {
                gezeigt: takt,
                uebrige: takt * 5,
                push,
                ..beobachter::Takte::default()
            },
        )))
    }
}

/// Der Protokoll-Begriff der Datenbank ist eine Zeichenkette; hier wird sie
/// wieder zum Typ. Steht hier und nicht in der Oberfläche, damit nicht jede
/// der drei Plattformen ihre eigene Lesart erfindet.
pub fn protokoll_aus_text(text: &str) -> Protokoll {
    Protokoll::aus_text(text)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Mutex as StdMutex;

    use super::*;
    use crate::ereignis::Ereignis;
    use crate::konto::Verschluesselung;

    /// Tresor für Tests. Nicht der echte Schlüsselbund: Ein Test, der in den
    /// Schlüsselbund des Benutzers schreibt, hinterlässt dort Einträge und
    /// scheitert auf jedem Rechner ohne laufenden Dienst.
    #[derive(Default)]
    struct Taschentresor {
        inhalt: StdMutex<HashMap<String, String>>,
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

    /// Ein Tresor, der sich weigert — für den Fall, der im Betrieb wirklich
    /// vorkommt: kein Schlüsselbund-Dienst, oder der Benutzer bricht die
    /// Freigabe ab.
    struct SperrigerTresor;

    impl Tresor for SperrigerTresor {
        fn lies(&self, _kennung: String) -> Ergebnis<Option<String>> {
            Ok(None)
        }

        fn schreib(&self, _kennung: String, _geheimnis: String) -> Ergebnis<()> {
            Err(Fehler::Speicher {
                grund: "kein Tresor".into(),
            })
        }

        fn loesche(&self, _kennung: String) -> Ergebnis<()> {
            Ok(())
        }
    }

    struct Taub;

    impl EreignisHoerer for Taub {
        fn hoere(&self, _ereignis: Ereignis) {}
    }

    fn entwurf() -> Kontoentwurf {
        Kontoentwurf {
            absendername: None,
            beschriftung: "Arbeit".into(),
            adresse: "post@beispiel.de".into(),
            protokoll: Protokoll::Imap,
            verbindung: Verbindungsdaten {
                host: "mail.beispiel.de".into(),
                port: 993,
                benutzer: "post@beispiel.de".into(),
                verschluesselung: Verschluesselung::Tls,
                anmeldeart: crate::konto::Anmeldeart::Passwort,
                anbieter: None,
                jmap_sitzung: None,
                smtp_host: Some("localhost".into()),
                smtp_port: Some(3465),
            },
            geheimnis: "Streng-geheim-42".into(),
        }
    }

    fn kern(tresor: Arc<dyn Tresor>) -> (Arc<Kern>, tempfile::TempDir) {
        let verzeichnis = tempfile::tempdir().expect("Verzeichnis");
        let kern = Kern::neu(
            Einrichtung {
                datenverzeichnis: verzeichnis.path().to_string_lossy().into_owned(),
            },
            tresor,
            Arc::new(Taub),
        )
        .expect("Kern");
        (kern, verzeichnis)
    }

    #[tokio::test]
    async fn anlegen_auflisten_entfernen() {
        let tresor = Arc::new(Taschentresor::default());
        let (kern, _verzeichnis) = kern(tresor.clone());

        assert!(kern.konten().await.expect("leer").is_empty());

        let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");

        let konten = kern.konten().await.expect("auflisten");
        assert_eq!(konten.len(), 1);
        assert_eq!(konten[0].adresse, "post@beispiel.de");
        // Noch nie verbunden ist kein Fehler.
        assert_eq!(konten[0].gesundheit, Gesundheit::Unbekannt);

        // Beide Hälften finden wieder zusammen.
        let (verbindung, geheimnis) = kern.zugang(&id).expect("Zugang");
        assert_eq!(verbindung.host, "mail.beispiel.de");
        assert_eq!(verbindung.port, 993);
        assert_eq!(geheimnis, "Streng-geheim-42");

        kern.konto_entfernen(id.clone()).await.expect("entfernen");
        assert!(kern.konten().await.expect("leer").is_empty());
        assert!(
            tresor.lies(tresor_kennung(&id)).expect("lesen").is_none(),
            "Tresoreintrag blieb liegen"
        );
    }

    fn aenderung_aus(einstellungen: Kontoeinstellungen) -> Kontoaenderung {
        Kontoaenderung {
            beschriftung: einstellungen.beschriftung,
            adresse: einstellungen.adresse,
            absendername: einstellungen.absendername,
            protokoll: einstellungen.protokoll,
            verbindung: einstellungen.verbindung,
            geheimnis: None,
        }
    }

    #[tokio::test]
    async fn bearbeiten_ohne_passwort_laesst_das_gespeicherte_stehen() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");

        let mut aenderung =
            aenderung_aus(kern.konto_einstellungen(id.clone()).await.expect("lesen"));
        aenderung.beschriftung = "Büro".into();
        aenderung.absendername = Some("  Bastian Henneberg ".into());
        aenderung.geheimnis = Some(String::new());
        kern.konto_bearbeiten(id.clone(), aenderung)
            .await
            .expect("bearbeiten");

        let danach = kern.konto_einstellungen(id.clone()).await.expect("lesen");
        assert_eq!(danach.beschriftung, "Büro");
        assert_eq!(danach.absendername.as_deref(), Some("Bastian Henneberg"));
        assert_eq!(kern.zugang(&id).expect("Zugang").1, "Streng-geheim-42");
    }

    #[tokio::test]
    async fn bearbeiten_mit_passwort_ersetzt_es() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        let mut aenderung =
            aenderung_aus(kern.konto_einstellungen(id.clone()).await.expect("lesen"));
        aenderung.geheimnis = Some("Neu-99".into());
        kern.konto_bearbeiten(id.clone(), aenderung)
            .await
            .expect("bearbeiten");
        assert_eq!(kern.zugang(&id).expect("Zugang").1, "Neu-99");
    }

    #[tokio::test]
    async fn ein_anderer_server_leert_den_bestand_ein_neuer_name_nicht() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        let ordner_anlegen = || {
            kern.speicher()
                .expect("speicher")
                .ordner_sichern(&format!("{id}/INBOX"), &id, "INBOX", '/')
                .expect("ordner");
        };
        let ordner_zahl = || -> i64 {
            kern.speicher()
                .expect("speicher")
                .verbindung()
                .query_row(
                    "SELECT count(*) FROM ordner WHERE konto_id = ?1",
                    [&id],
                    |z| z.get(0),
                )
                .expect("zaehlen")
        };

        ordner_anlegen();
        let mut aenderung =
            aenderung_aus(kern.konto_einstellungen(id.clone()).await.expect("lesen"));
        aenderung.beschriftung = "Umbenannt".into();
        kern.konto_bearbeiten(id.clone(), aenderung)
            .await
            .expect("bearbeiten");
        assert_eq!(ordner_zahl(), 1, "eine neue Beschriftung wirft nichts weg");

        let mut aenderung =
            aenderung_aus(kern.konto_einstellungen(id.clone()).await.expect("lesen"));
        aenderung.protokoll = Protokoll::Jmap;
        kern.konto_bearbeiten(id.clone(), aenderung)
            .await
            .expect("bearbeiten");
        assert_eq!(ordner_zahl(), 0, "IMAP-Kennungen gelten bei JMAP nicht");
    }

    #[tokio::test]
    async fn bearbeiten_ohne_adresse_wird_abgelehnt() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        let mut aenderung =
            aenderung_aus(kern.konto_einstellungen(id.clone()).await.expect("lesen"));
        aenderung.adresse = "  ".into();
        assert!(matches!(
            kern.konto_bearbeiten(id, aenderung).await,
            Err(Fehler::Eingabe { .. })
        ));
    }

    #[tokio::test]
    async fn zu_grosse_anhaenge_gehen_gar_nicht_erst_ins_netz() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let id = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        // Kein Server antwortet für dieses Konto. Käme die Prüfung erst
        // nach dem Verbinden, wäre der Fehler einer des Netzes oder der
        // Anmeldung — nicht der Eingabe.
        let ergebnis = kern
            .senden(Sendeauftrag {
                konto_id: id,
                art: Schreibart::Neu,
                bezug_nachricht_id: None,
                an: "kunde@beispiel.de".into(),
                kopie: String::new(),
                blindkopie: String::new(),
                betreff: "Zu groß".into(),
                text: "Anbei".into(),
                dateien: vec![crate::schreiben::Datei {
                    dateiname: "gross.bin".into(),
                    medientyp: None,
                    inhalt: vec![0; crate::schreiben::ANHAENGE_HOECHSTENS as usize + 1],
                }],
            })
            .await;
        assert!(
            matches!(ergebnis, Err(Fehler::Eingabe { .. })),
            "{ergebnis:?}"
        );
    }

    #[tokio::test]
    async fn das_geheimnis_steht_nicht_in_der_datenbankdatei() {
        let (kern, verzeichnis) = kern(Arc::new(Taschentresor::default()));
        kern.konto_anlegen(entwurf()).await.expect("anlegen");

        // WAL abschliessen, sonst steckt der Inhalt noch im Begleitjournal
        // und der Test prüft eine halbe Datei.
        drop(kern);

        let mut gefunden = Vec::new();
        for eintrag in std::fs::read_dir(verzeichnis.path()).expect("lesen") {
            let pfad = eintrag.expect("Eintrag").path();
            let rohdaten = std::fs::read(&pfad).unwrap_or_default();
            if rohdaten
                .windows(b"Streng-geheim-42".len())
                .any(|fenster| fenster == b"Streng-geheim-42")
            {
                gefunden.push(pfad);
            }
        }

        assert!(
            gefunden.is_empty(),
            "Das Passwort steht im Klartext auf der Platte: {gefunden:?}"
        );
    }

    #[tokio::test]
    async fn ohne_tresor_entsteht_kein_halbes_konto() {
        let (kern, _verzeichnis) = kern(Arc::new(SperrigerTresor));

        let fehler = kern.konto_anlegen(entwurf()).await;
        assert!(fehler.is_err(), "Anlegen muss scheitern");

        assert!(
            kern.konten().await.expect("auflisten").is_empty(),
            "Es bleibt ein Konto zurück, dessen Geheimnis nirgends liegt"
        );
    }

    #[tokio::test]
    async fn ein_konto_ohne_adresse_wird_abgelehnt() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));

        let mut ohne = entwurf();
        ohne.adresse = "   ".into();
        assert!(kern.konto_anlegen(ohne).await.is_err());
    }

    #[tokio::test]
    async fn ohne_beschriftung_traegt_das_konto_seine_adresse() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));

        let mut ohne = entwurf();
        ohne.beschriftung = String::new();
        kern.konto_anlegen(ohne).await.expect("anlegen");

        let konten = kern.konten().await.expect("auflisten");
        assert_eq!(konten[0].beschriftung, "post@beispiel.de");
    }

    /// #11523: Abgelegtes HTML stammt vom Bereiniger zur Zeit des Abholens.
    /// Hatte der einen Fehler, heilt das Öffnen die Mail aus der Rohfassung.
    #[tokio::test]
    async fn gespraech_bereinigt_html_frisch_aus_der_rohfassung() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let mut ohne_netz = entwurf();
        ohne_netz.verbindung.host = "127.0.0.1".into();
        ohne_netz.verbindung.port = 1;
        let konto = kern.konto_anlegen(ohne_netz).await.expect("anlegen");
        let ordner = format!("{konto}/INBOX");
        {
            let mut speicher = kern.speicher().expect("Speicher");
            speicher
                .ordner_sichern(&ordner, &konto, "INBOX", '/')
                .expect("Ordner");
            let zeile = mail_store::Nachrichtenzeile {
                id: format!("{ordner}/1"),
                konto_id: konto.clone(),
                ordner_id: ordner.clone(),
                server_kennung: "1".into(),
                message_id: None,
                thread_schluessel: "t".into(),
                betreff: "Versand".into(),
                betreff_normalisiert: "versand".into(),
                von_name: None,
                von_adresse: "a@beispiel.de".into(),
                gesendet_am: 1,
                groesse: 1,
                flaggen: String::new(),
                gelesen: false,
                markiert: false,
                hat_anhang: false,
                empfaenger: None,
            };
            speicher.nachrichten_schreiben(&[zeile]).expect("schreiben");
            let roh = "From: a@beispiel.de\r\nTo: b@beispiel.de\r\nSubject: Versand\r\n\
                       Content-Type: text/html; charset=utf-8\r\n\r\n\
                       <p>Davor</p><!-- chokes on web fonts --><p>Zustellung morgen</p>\r\n";
            // So hat es der alte Bereiniger abgelegt: Kommentar ohne Ende.
            let alt = "<p>Davor</p><!-- chokes><p>Zustellung morgen</p>";
            speicher
                .koerper_schreiben(&format!("{ordner}/1"), None, Some(alt), roh.as_bytes())
                .expect("Körper");
        }
        let gespraech = kern
            .gespraech(ordner.clone(), "t".into())
            .await
            .expect("Gespräch");
        let crate::ansicht::Koerper::Html { html, .. } = &gespraech[0].koerper else {
            panic!("HTML erwartet");
        };
        assert_eq!(html.trim(), "<p>Davor</p><p>Zustellung morgen</p>");
    }

    /// Ohne Netz: Nur die genannte Nachricht wird gelesen, und genau ein
    /// Auftrag wartet auf den Server.
    #[tokio::test]
    async fn einzelne_nachricht_gelesen_laesst_die_uebrigen_ungelesen() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let mut ohne_netz = entwurf();
        ohne_netz.verbindung.host = "127.0.0.1".into();
        ohne_netz.verbindung.port = 1;
        let konto = kern.konto_anlegen(ohne_netz).await.expect("anlegen");
        let ordner = format!("{konto}/INBOX");
        {
            let mut speicher = kern.speicher().expect("Speicher");
            speicher
                .ordner_sichern(&ordner, &konto, "INBOX", '/')
                .expect("Ordner");
            let zeilen: Vec<_> = (0..3)
                .map(|stelle| mail_store::Nachrichtenzeile {
                    id: format!("{ordner}/{stelle}"),
                    konto_id: konto.clone(),
                    ordner_id: ordner.clone(),
                    server_kennung: stelle.to_string(),
                    message_id: None,
                    thread_schluessel: "t".into(),
                    betreff: "Angebot".into(),
                    betreff_normalisiert: "angebot".into(),
                    von_name: None,
                    von_adresse: "a@beispiel.de".into(),
                    gesendet_am: stelle,
                    groesse: 1,
                    flaggen: String::new(),
                    gelesen: false,
                    markiert: false,
                    hat_anhang: false,
                    empfaenger: None,
                })
                .collect();
            speicher.nachrichten_schreiben(&zeilen).expect("schreiben");
            for zeile in &zeilen {
                speicher
                    .koerper_schreiben(&zeile.id, Some("Text"), None, b"")
                    .expect("Körper");
            }
        }

        let setzen = |nummer: &str| {
            kern.nachrichten_gelesen_setzen(
                ordner.clone(),
                "t".into(),
                vec![format!("{ordner}/{nummer}")],
                true,
            )
        };
        setzen("1").await.expect("lokal gilt es auch ohne Netz");

        let ungelesen: Vec<bool> = kern
            .gespraech(ordner.clone(), "t".into())
            .await
            .expect("Gespräch")
            .iter()
            .map(|nachricht| nachricht.ungelesen)
            .collect();
        assert_eq!(ungelesen, [true, false, true]);
        assert_eq!(
            kern.offene_auftraege(konto.clone()).await.expect("offen"),
            1
        );
        assert!(
            setzen("9").await.is_err(),
            "die gibt es in dem Gespräch nicht"
        );
    }

    /// Ein Postfach mit genau einer Mail. Zählt, wie oft sie geholt wurde,
    /// und merkt sich, was verschickt wurde.
    #[derive(Default)]
    struct Einmailserver {
        geholt: StdMutex<Vec<(String, String)>>,
        gesendet: StdMutex<Vec<Vec<u8>>>,
    }

    #[async_trait::async_trait]
    impl Kontobackend for Einmailserver {
        async fn ordner(&self) -> mail_proto::Ergebnis<Vec<mail_proto::Ordner>> {
            Ok(Vec::new())
        }
        async fn kopfzeilen(
            &self,
            _pfad: &str,
            _marke: Option<&str>,
            _anzahl: u32,
        ) -> mail_proto::Ergebnis<mail_proto::Seite> {
            Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
        }
        async fn rohfassung(&self, pfad: &str, kennung: &str) -> mail_proto::Ergebnis<Vec<u8>> {
            self.geholt
                .lock()
                .unwrap()
                .push((pfad.to_owned(), kennung.to_owned()));
            Ok(
                b"From: Kunde <kunde@beispiel.de>\r\nTo: post@beispiel.de\r\n\
                Subject: Ziegel\r\nMessage-ID: <ziegel@beispiel.de>\r\nMIME-Version: 1.0\r\n\
                Content-Type: multipart/mixed; boundary=g\r\n\r\n\
                --g\r\nContent-Type: text/plain\r\n\r\nWann kommen sie?\r\n\
                --g\r\nContent-Type: application/pdf; name=plan.pdf\r\n\
                Content-Disposition: attachment; filename=plan.pdf\r\n\r\nPLAN\r\n--g--\r\n"
                    .to_vec(),
            )
        }
        async fn flaggen_setzen(
            &self,
            _pfad: &str,
            _kennung: &str,
            _setzen: &[mail_proto::Flagge],
            _loeschen: &[mail_proto::Flagge],
        ) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn verschieben(&self, _: &str, _: &str, _: &str) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn anhaengen(
            &self,
            _pfad: &str,
            _roh: &[u8],
            _empfangen_am: i64,
            _flaggen: &[mail_proto::Flagge],
        ) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn senden(
            &self,
            roh: &[u8],
            _absender: &str,
            _empfaenger: &[String],
        ) -> mail_proto::Ergebnis<()> {
            self.gesendet.lock().unwrap().push(roh.to_vec());
            Ok(())
        }
        async fn nach_message_id(
            &self,
            _pfad: &str,
            _message_id: &str,
        ) -> mail_proto::Ergebnis<Vec<mail_proto::Fundort>> {
            Ok(Vec::new())
        }
        async fn endgueltig_loeschen(
            &self,
            _pfad: &str,
            _fundort: &mail_proto::Fundort,
        ) -> mail_proto::Ergebnis<bool> {
            Ok(true)
        }
        async fn entwuerfe_ordner_anlegen(&self) -> mail_proto::Ergebnis<String> {
            Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
        }
    }

    /// Ein Kern, der eine Mail nur aus den Kopfzeilen kennt — abgeglichen,
    /// nie geöffnet. Der Ordnerpfad trägt absichtlich einen Schrägstrich.
    async fn ungeoeffnet() -> (Arc<Kern>, Arc<Einmailserver>, String, tempfile::TempDir) {
        let (kern, verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let konto = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        let ordner = format!("{konto}/Kunden/Nord");
        {
            let mut speicher = kern.speicher().expect("Speicher");
            speicher
                .ordner_sichern(&ordner, &konto, "Kunden/Nord", '/')
                .expect("Ordner");
            speicher
                .nachrichten_schreiben(&[mail_store::Nachrichtenzeile {
                    id: format!("{ordner}/7"),
                    konto_id: konto.clone(),
                    ordner_id: ordner,
                    server_kennung: "7".into(),
                    message_id: Some("ziegel@beispiel.de".into()),
                    thread_schluessel: "t".into(),
                    betreff: "Ziegel".into(),
                    betreff_normalisiert: "ziegel".into(),
                    von_name: None,
                    von_adresse: "kunde@beispiel.de".into(),
                    gesendet_am: 1,
                    groesse: 1,
                    flaggen: String::new(),
                    gelesen: false,
                    markiert: false,
                    hat_anhang: true,
                    empfaenger: None,
                }])
                .expect("schreiben");
        }
        let server = Arc::new(Einmailserver::default());
        kern.gemerkte_backends()
            .expect("Verbindungen")
            .insert(konto.clone(), server.clone());
        (kern, server, konto, verzeichnis)
    }

    #[tokio::test]
    async fn antworten_holt_den_koerper_selbst() {
        let (kern, server, konto, _verzeichnis) = ungeoeffnet().await;

        kern.antworten(
            format!("{konto}/Kunden/Nord"),
            "t".into(),
            "Am Montag.".into(),
        )
        .await
        .expect("antworten, ohne vorher zu öffnen");

        assert_eq!(
            *server.geholt.lock().unwrap(),
            [("Kunden/Nord".to_owned(), "7".to_owned())],
            "genau einmal geholt — danach liegt sie im Bestand"
        );
        let mail = String::from_utf8_lossy(&server.gesendet.lock().unwrap()[0]).into_owned();
        assert!(mail.contains("In-Reply-To: <ziegel@beispiel.de>"), "{mail}");
        // Antworten ist nicht Öffnen: Gelesen setzt der Kern dabei nichts.
        let seite = kern
            .threads(format!("{konto}/Kunden/Nord"), None, 10)
            .await
            .expect("Liste");
        assert!(seite.zeilen[0].ungelesen);
    }

    #[tokio::test]
    async fn weiterleiten_und_anhang_holen_den_koerper_selbst() {
        let (kern, server, konto, _verzeichnis) = ungeoeffnet().await;
        kern.senden(Sendeauftrag {
            konto_id: konto.clone(),
            art: Schreibart::Weiterleiten,
            bezug_nachricht_id: Some(format!("{konto}/Kunden/Nord/7")),
            an: "bau@beispiel.de".into(),
            kopie: String::new(),
            blindkopie: String::new(),
            betreff: "Fwd: Ziegel".into(),
            text: "Zur Kenntnis".into(),
            dateien: Vec::new(),
        })
        .await
        .expect("weiterleiten");
        let mail = String::from_utf8_lossy(&server.gesendet.lock().unwrap()[0]).into_owned();
        assert!(mail.contains("plan.pdf"), "der Anhang fehlt: {mail}");

        let (kern, _server, konto, _verzeichnis) = ungeoeffnet().await;
        let anhang = kern
            .anhang(format!("{konto}/Kunden/Nord/7/anhang/0"))
            .await
            .expect("Anhang");
        assert_eq!(anhang.inhalt, b"PLAN");
    }

    #[tokio::test]
    async fn eine_fremde_nachricht_wird_auch_jetzt_nicht_geholt() {
        let (kern, server, konto, _verzeichnis) = ungeoeffnet().await;
        let anderes = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        let ergebnis = kern
            .schreibvorlage(
                anderes,
                Schreibart::Weiterleiten,
                Some(format!("{konto}/Kunden/Nord/7")),
            )
            .await;
        assert!(
            matches!(ergebnis, Err(Fehler::NichtGefunden { .. })),
            "{ergebnis:?}"
        );
        assert!(server.geholt.lock().unwrap().is_empty());
    }

    /// Eine Nachricht im Eingang, mit Körper; `gesendet_am` wie beim
    /// Abgleich (ohne `Date:` das Eingangsdatum des Servers).
    async fn eine_nachricht(
        roh: &str,
        gesendet_am: i64,
    ) -> (Arc<Kern>, String, String, tempfile::TempDir) {
        let (kern, verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let konto = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        let ordner = format!("{konto}/INBOX");
        let id = format!("{ordner}/1");
        let mut speicher = kern.speicher().expect("Speicher");
        speicher
            .ordner_sichern(&ordner, &konto, "INBOX", '/')
            .expect("Ordner");
        speicher
            .nachrichten_schreiben(&[mail_store::Nachrichtenzeile {
                id: id.clone(),
                konto_id: konto.clone(),
                ordner_id: ordner.clone(),
                server_kennung: "1".into(),
                message_id: None,
                thread_schluessel: "t1".into(),
                betreff: "Angebot".into(),
                betreff_normalisiert: "angebot".into(),
                von_name: None,
                von_adresse: "kunde@beispiel.de".into(),
                gesendet_am,
                groesse: 1,
                flaggen: String::new(),
                gelesen: true,
                markiert: false,
                hat_anhang: false,
                empfaenger: None,
            }])
            .expect("schreiben");
        speicher
            .koerper_schreiben(&id, None, None, roh.as_bytes())
            .expect("Körper");
        drop(speicher);
        (kern, konto, id, verzeichnis)
    }

    /// #11537: Fehlt `Date:`, nimmt das Zitat das Eingangsdatum wie die
    /// Leseansicht — nicht den 01.01.1970. Mit `Date:` gilt weiter `Date:`.
    #[tokio::test]
    async fn zitat_ohne_date_nimmt_das_eingangsdatum() {
        const EINGANG: i64 = 1_765_706_400_000;
        let ohne = "From: kunde@beispiel.de\r\nTo: ich@beispiel.de\r\nSubject: Angebot\r\n\
                    Content-Type: text/plain; charset=utf-8\r\n\r\nHallo\r\n";
        let (kern, konto, id, _verzeichnis) = eine_nachricht(ohne, EINGANG).await;
        let vorlage = kern
            .schreibvorlage(konto, Schreibart::Antworten, Some(id))
            .await
            .expect("Vorlage");
        assert_eq!(vorlage.zitat.expect("Zitat").gesendet_am, EINGANG);

        let mit = format!("Date: Tue, 14 Nov 2023 22:13:20 +0000\r\n{ohne}");
        let (kern, konto, id, _verzeichnis) = eine_nachricht(&mit, EINGANG).await;
        let vorlage = kern
            .schreibvorlage(konto, Schreibart::Antworten, Some(id))
            .await
            .expect("Vorlage");
        assert_eq!(vorlage.zitat.expect("Zitat").gesendet_am, 1_700_000_000_000);
    }

    /// #11537: Das Zitat einer Mail mit `javascript:`, `on*` und `<script>`
    /// in einer Tabelle (bewahrter Block) trägt davon nichts — weder in der
    /// Vorlage noch in der Mail, die daraus gebaut wird. Gewöhnliche
    /// Verweise bleiben.
    #[tokio::test]
    async fn zitat_traegt_nichts_ausfuehrbares_weiter() {
        let roh = "From: kunde@beispiel.de\r\nTo: ich@beispiel.de\r\nSubject: Angebot\r\n\
                   Content-Type: text/html; charset=utf-8\r\n\r\n\
                   <table><tr><td><a href=\"https://beispiel.de/web\">Web</a> \
                   <a href=\"javascript:alert(1)\" onclick=\"boese()\">J</a> \
                   <a href=\"mailto:k@beispiel.de\">Mail</a>\
                   <img src=\"cid:x\" onerror=\"boese()\"><script>boese()</script></td></tr></table>\r\n";
        let (kern, konto, id, _verzeichnis) = eine_nachricht(roh, 1).await;
        for art in [
            Schreibart::Antworten,
            Schreibart::AllenAntworten,
            Schreibart::Weiterleiten,
        ] {
            let zitat = kern
                .schreibvorlage(konto.clone(), art, Some(id.clone()))
                .await
                .expect("Vorlage")
                .zitat
                .expect("Zitat");
            let Some(crate::schreibdokument::Blockart::Bewahrt { html }) =
                zitat.dokument.bloecke.first().map(|block| &block.art)
            else {
                panic!("Tabelle nicht bewahrt: {:?}", zitat.dokument);
            };
            let gebaut = crate::schreibdokument::als_html(&zitat.dokument);
            for html in [html.as_str(), gebaut.as_str()] {
                let klein = html.to_ascii_lowercase();
                for boese in ["javascript:", "onclick", "onerror", "<script"] {
                    assert!(!klein.contains(boese), "{art:?}: {boese} in {html}");
                }
                for bleibt in [
                    r#"href="https://beispiel.de/web""#,
                    r#"href="mailto:k@beispiel.de""#,
                ] {
                    assert!(html.contains(bleibt), "{art:?}: {bleibt} fehlt in {html}");
                }
            }
        }
    }

    /// Der Nachbau auf einem Gerät mit Bestand von vor dem Index: in
    /// Stapeln, und ein abgebrochener Lauf (App beendet) setzt beim Rest an,
    /// statt von vorn zu beginnen oder etwas doppelt zu machen.
    #[tokio::test]
    async fn suche_wird_stapelweise_und_fortsetzbar_nachgetragen() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let konto = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        let ordner = format!("{konto}/INBOX");
        {
            let mut speicher = kern.speicher().expect("Speicher");
            speicher
                .ordner_sichern(&ordner, &konto, "INBOX", '/')
                .expect("Ordner");
            let zeilen: Vec<_> = (0..3)
                .map(|stelle| mail_store::Nachrichtenzeile {
                    id: format!("{ordner}/{stelle}"),
                    konto_id: konto.clone(),
                    ordner_id: ordner.clone(),
                    server_kennung: stelle.to_string(),
                    message_id: None,
                    thread_schluessel: format!("t{stelle}"),
                    betreff: format!("Mail {stelle}"),
                    betreff_normalisiert: format!("mail {stelle}"),
                    von_name: None,
                    von_adresse: "a@beispiel.de".into(),
                    gesendet_am: stelle,
                    groesse: 1,
                    flaggen: String::new(),
                    gelesen: false,
                    markiert: false,
                    hat_anhang: false,
                    // Schon bekannt: Hier geht es um den Suchindex.
                    empfaenger: Some("[[],[]]".into()),
                })
                .collect();
            speicher.nachrichten_schreiben(&zeilen).expect("schreiben");
            for stelle in 0..3 {
                let roh = format!(
                    "From: a@beispiel.de\r\nTo: Bauleitung <bau@firma.de>\r\n\
                     Subject: Mail {stelle}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nDie Ziegel kommen am Montag.\r\n"
                );
                speicher
                    .koerper_schreiben(
                        &format!("{ordner}/{stelle}"),
                        Some("Die Ziegel kommen am Montag."),
                        None,
                        roh.as_bytes(),
                    )
                    .expect("Körper");
            }
            // So steht es auf einem Gerät, das Fassung 5 gerade bekommt.
            speicher
                .verbindung()
                .execute("DELETE FROM suchtext", [])
                .expect("leeren");
        }
        let treffer = |wort: &str| {
            let kern = kern.clone();
            let konto = konto.clone();
            let wort = wort.to_owned();
            async move {
                kern.suchen(konto, wort, 10)
                    .await
                    .expect("suchen")
                    .treffer
                    .len()
            }
        };
        assert_eq!(treffer("mail").await, 0);

        // Zwei Stapel à 2: erst Kopfzeilen …
        assert_eq!(kern.suche_nachtragen(2).await.expect("nachtragen"), 2);
        // … hier „beendet" die App. Der nächste Start macht weiter:
        assert_eq!(kern.suche_nachtragen(2).await.expect("nachtragen"), 1);
        assert_eq!(treffer("mail").await, 3, "alle Kopfzeilen da");
        assert_eq!(treffer("ziegel").await, 0, "Texte noch nicht");

        assert_eq!(kern.suche_nachtragen(2).await.expect("nachtragen"), 2);
        assert_eq!(treffer("ziegel").await, 2);
        assert_eq!(kern.suche_nachtragen(2).await.expect("nachtragen"), 1);
        assert_eq!(
            kern.suche_nachtragen(2).await.expect("nachtragen"),
            0,
            "fertig"
        );
        assert_eq!(treffer("ziegel").await, 3);
        assert_eq!(
            treffer("bauleitung").await,
            3,
            "Empfänger aus der Rohfassung"
        );

        let ergebnis = kern
            .suchen(konto.clone(), "ziegel".into(), 10)
            .await
            .expect("suchen");
        assert!(ergebnis.nur_lokal);
        assert_eq!(ergebnis.abfrage, "ziegel");
        assert!(
            ergebnis.treffer[0]
                .ausschnitt
                .iter()
                .any(|stueck| stueck.hervorgehoben && stueck.text == "Ziegel")
        );
    }

    /// Ein Server, dessen Suche in drei Ordnern dreierlei ergibt: INBOX hat
    /// inzwischen eine andere UIDVALIDITY, „Archiv" liefert einen Fund,
    /// „Kaputt" lehnt ab.
    struct Suchserver;

    #[async_trait::async_trait]
    impl Kontobackend for Suchserver {
        async fn ordner(&self) -> mail_proto::Ergebnis<Vec<mail_proto::Ordner>> {
            Ok(["INBOX", "Archiv", "Kaputt"]
                .into_iter()
                .map(|pfad| mail_proto::Ordner {
                    pfad: pfad.into(),
                    name: pfad.into(),
                    trenner: '/',
                    gesamt: 0,
                    ungelesen: 0,
                    rolle: None,
                    uidvalidity: None,
                    highestmodseq: None,
                })
                .collect())
        }
        async fn suchen(
            &self,
            pfade: &[String],
            abfrage: &str,
            _anzahl: u32,
        ) -> mail_proto::Ergebnis<mail_proto::Serversuche> {
            assert_eq!(pfade, ["INBOX", "Archiv", "Kaputt"]);
            assert_eq!(abfrage, "Kellerfund");
            let fund = |pfad: &str, kennung: &str, uidvalidity| mail_proto::Serverfund {
                pfad: pfad.into(),
                kopfzeilen: mail_proto::Kopfzeilen {
                    kennung: kennung.into(),
                    message_id: Some(format!("{kennung}@beispiel.de")),
                    in_reply_to: None,
                    references: Vec::new(),
                    betreff: "Alte Unterlagen".into(),
                    von_name: None,
                    von: "archiv@beispiel.de".into(),
                    an: Vec::new(),
                    kopie: Vec::new(),
                    gesendet_am: 1_551_686_400_000,
                    groesse: 1,
                    flaggen: vec![mail_proto::Flagge::Gelesen],
                },
                uidvalidity: Some(uidvalidity),
            };
            Ok(mail_proto::Serversuche {
                funde: vec![fund("INBOX", "3", 5), fund("Archiv", "8", 9)],
                abgelehnt: vec!["Kaputt".into()],
            })
        }
        async fn kopfzeilen(
            &self,
            _pfad: &str,
            _marke: Option<&str>,
            _anzahl: u32,
        ) -> mail_proto::Ergebnis<mail_proto::Seite> {
            Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
        }
        async fn rohfassung(&self, pfad: &str, kennung: &str) -> mail_proto::Ergebnis<Vec<u8>> {
            assert_eq!((pfad, kennung), ("Archiv", "8"), "nur der neue Fund");
            Ok(b"From: archiv@beispiel.de\r\nSubject: Alte Unterlagen\r\n\
                 Message-ID: <8@beispiel.de>\r\n\r\nIm Keller lag ein Kellerfund.\r\n"
                .to_vec())
        }
        async fn flaggen_setzen(
            &self,
            _: &str,
            _: &str,
            _: &[mail_proto::Flagge],
            _: &[mail_proto::Flagge],
        ) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn verschieben(&self, _: &str, _: &str, _: &str) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn anhaengen(
            &self,
            _: &str,
            _: &[u8],
            _: i64,
            _: &[mail_proto::Flagge],
        ) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn senden(&self, _: &[u8], _: &str, _: &[String]) -> mail_proto::Ergebnis<()> {
            Ok(())
        }
        async fn nach_message_id(
            &self,
            _: &str,
            _: &str,
        ) -> mail_proto::Ergebnis<Vec<mail_proto::Fundort>> {
            Ok(Vec::new())
        }
        async fn endgueltig_loeschen(
            &self,
            _: &str,
            _: &mail_proto::Fundort,
        ) -> mail_proto::Ergebnis<bool> {
            Ok(true)
        }
        async fn entwuerfe_ordner_anlegen(&self) -> mail_proto::Ergebnis<String> {
            Err(mail_proto::Protokollfehler::NochNichtGebaut("Test"))
        }
    }

    #[tokio::test]
    async fn serverfunde_landen_in_der_lokalen_suche_ausser_bei_fremdem_bestand() {
        let (kern, _verzeichnis) = kern(Arc::new(Taschentresor::default()));
        let konto = kern.konto_anlegen(entwurf()).await.expect("anlegen");
        let eingang = format!("{konto}/INBOX");
        let archiv = format!("{konto}/Archiv");
        {
            // Die INBOX kennt dieses Gerät mit einer anderen UIDVALIDITY:
            // UID 3 dort ist eine andere Nachricht als die beim Server.
            let speicher = kern.speicher().expect("Speicher");
            speicher
                .ordner_sichern(&eingang, &konto, "INBOX", '/')
                .expect("Ordner");
            speicher.uidvalidity_merken(&eingang, 4).expect("merken");
        }

        let ergebnis = kern
            .suchen_bei(&Suchserver, konto.clone(), "Kellerfund".into(), 50)
            .await
            .expect("suchen");

        assert!(!ergebnis.nur_lokal);
        assert_eq!(ergebnis.treffer.len(), 1);
        assert_eq!(ergebnis.treffer[0].ordner_id, archiv);
        assert!(
            ergebnis.treffer[0]
                .ausschnitt
                .iter()
                .any(|stueck| stueck.hervorgehoben && stueck.text == "Kellerfund"),
            "Körper geholt: {:?}",
            ergebnis.treffer[0].ausschnitt
        );
        let mut nicht = ergebnis.nicht_durchsucht.clone();
        nicht.sort();
        assert_eq!(nicht, [eingang.clone(), format!("{konto}/Kaputt")]);

        let speicher = kern.speicher().expect("Speicher");
        // Nichts in die INBOX geschrieben, ihre UIDVALIDITY nicht angetastet;
        // die des Archivs gemerkt, damit der nächste Abgleich sie prüft.
        assert!(
            speicher
                .server_kennungen(&eingang)
                .expect("INBOX")
                .is_empty()
        );
        assert_eq!(speicher.uidvalidity(&eingang).expect("INBOX"), Some(4));
        assert_eq!(speicher.uidvalidity(&archiv).expect("Archiv"), Some(9));
        assert_eq!(speicher.server_kennungen(&archiv).expect("Archiv"), ["8"]);
    }
}

#[cfg(test)]
mod gesendet_tests {
    use super::{gesendet_finden, ordner_mit_rolle};

    fn ordner(pfad: &str, rolle: Option<&str>) -> mail_proto::Ordner {
        mail_proto::Ordner {
            pfad: pfad.to_owned(),
            name: pfad.rsplit(['/', '.']).next().unwrap_or(pfad).to_owned(),
            trenner: '.',
            gesamt: 0,
            ungelesen: 0,
            rolle: rolle.map(str::to_owned),
            uidvalidity: None,
            highestmodseq: None,
        }
    }

    #[test]
    fn jmap_nimmt_den_port_nur_wenn_er_vom_ueblichen_abweicht() {
        assert_eq!(
            crate::kern::jmap_basis("mail.beispiel.de", 443),
            "https://mail.beispiel.de"
        );
        assert_eq!(
            crate::kern::jmap_basis("mail.beispiel.de", 8443),
            "https://mail.beispiel.de:8443"
        );
    }

    #[test]
    fn die_rolle_schlaegt_den_namen() {
        let liste = [
            ordner("Gesendet", None),
            ordner("Archiv/Postausgang", Some("sent")),
        ];
        assert_eq!(
            gesendet_finden(&liste).as_deref(),
            Some("Archiv/Postausgang")
        );
    }

    #[test]
    fn ohne_rolle_hilft_der_name() {
        for name in [
            "Sent",
            "Gesendet",
            "Sent Items",
            "Gesendete Elemente",
            "INBOX.Gesendet",
        ] {
            let liste = [ordner("INBOX", None), ordner(name, None)];
            assert_eq!(
                gesendet_finden(&liste).as_deref(),
                Some(name),
                "nicht gefunden: {name}"
            );
        }
    }

    #[test]
    fn ein_aehnlicher_name_zaehlt_nicht() {
        // Sonst landet die Kopie im Ablageordner eines Kunden.
        let liste = [
            ordner("INBOX", None),
            ordner("Rechnungen gesendet 2024", None),
        ];
        assert_eq!(gesendet_finden(&liste), None);
    }

    #[test]
    fn ohne_treffer_kein_rateversuch() {
        let liste = [ordner("INBOX", None), ordner("Entwürfe", None)];
        assert_eq!(gesendet_finden(&liste), None);
    }

    #[test]
    fn papierkorb_und_archiv_ueber_rolle_und_name() {
        let ueber_rolle = [ordner("INBOX", None), ordner("Irgendwas", Some("trash"))];
        assert_eq!(
            ordner_mit_rolle(&ueber_rolle, "trash").as_deref(),
            Some("Irgendwas")
        );

        for (name, rolle) in [
            ("Papierkorb", "trash"),
            ("Deleted Items", "trash"),
            ("Gelöschte Elemente", "trash"),
            ("Archiv", "archive"),
            ("Archives", "archive"),
            ("Entwürfe", "drafts"),
            ("Spam", "junk"),
        ] {
            let liste = [ordner("INBOX", None), ordner(name, None)];
            assert_eq!(
                ordner_mit_rolle(&liste, rolle).as_deref(),
                Some(name),
                "{name} nicht als {rolle} erkannt"
            );
        }
    }

    #[test]
    fn archivieren_bei_gmail_heisst_alle_nachrichten() {
        let gmail = [
            ordner("INBOX", None),
            ordner("[Gmail]/Alle Nachrichten", Some("all")),
            ordner("[Gmail]/Papierkorb", Some("trash")),
        ];
        assert_eq!(
            ordner_mit_rolle(&gmail, "archive").as_deref(),
            Some("[Gmail]/Alle Nachrichten")
        );
        // Ein echtes Archiv geht vor, und für andere Rollen gilt das nicht.
        let mit_archiv = [ordner("Alles", Some("all")), ordner("Archiv", None)];
        assert_eq!(
            ordner_mit_rolle(&mit_archiv, "archive").as_deref(),
            Some("Archiv")
        );
        assert_eq!(ordner_mit_rolle(&gmail, "sent"), None);
    }

    #[test]
    fn verbindungsdaten_von_vor_der_browser_anmeldung_bleiben_lesbar() {
        let alt = r#"{"host":"h","port":993,"benutzer":"b","verschluesselung":"Tls",
            "jmap_sitzung":null,"anmeldeart":"Passwort","smtp_host":null,"smtp_port":null}"#;
        let daten: crate::Verbindungsdaten = serde_json::from_str(alt).expect("lesbar");
        assert_eq!(daten.anbieter, None);
    }

    #[test]
    fn ein_aehnlich_benannter_ordner_ist_kein_papierkorb() {
        // „Papierkorb 2024" ist ein Ablageordner. Wer ihn für den
        // Papierkorb hält, wirft Post an eine Stelle, an der sie niemand
        // sucht — und löscht sie beim Leeren mit.
        let liste = [ordner("INBOX", None), ordner("Papierkorb 2024", None)];
        assert_eq!(ordner_mit_rolle(&liste, "trash"), None);
    }
}
