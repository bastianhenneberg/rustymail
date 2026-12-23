//! Entwürfe in der Oberfläche: wann gesichert wird, und wie aus einer Zeile
//! im Ordner „Entwürfe" wieder eine Schreibmaske wird.
//!
//! Auf dieses Gerät nach jeder Pause im Tippen, spätestens alle paar
//! Sekunden; zum Server erst, wenn länger Ruhe ist oder die Maske zugeht.
//! Jede Fassung dort ist eine neue Nachricht, und die alte wird gelöscht —
//! das soll nicht im Takt der Tastatur geschehen.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::*;
use mail_core::{Entwurf, Entwurfsinhalt, Kern, Ordnerrolle, Schreibart};

use crate::editor::Schreibereignis;
use crate::{Postfach, Schreibmaske, dateien_lesen, leise, zeitpunkt_lang};

/// Key context of the compose form: Ctrl+Enter sends from anywhere in it.
pub(crate) const KONTEXT_MASKE: &str = "Schreibmaske";

actions!(rustymail, [SendMail]);

/// Ctrl+Enter (⌘↩ on the Mac) sends, as in Outlook, Gmail, Thunderbird,
/// Spark and Mimestream. In the address fields the field itself reports it
/// (`InputEvent::PressEnter { secondary: true }`, see `beobachten`).
pub(crate) fn compose_keys() -> Vec<KeyBinding> {
    vec![KeyBinding::new(
        strg!("enter"),
        SendMail,
        Some(KONTEXT_MASKE),
    )]
}

/// A field of the mail header: no box, and the text starts where the
/// "Von" line does.
pub(crate) fn kopffeld(feld: &Entity<InputState>) -> Input {
    Input::new(feld).appearance(false).px_0()
}

/// One line of the mail header: a narrow grey label, then the field, a
/// rule below — a header, not a form of boxes.
pub(crate) fn kopfzeile(beschriftung: &'static str, cx: &App) -> Div {
    h_flex()
        .min_h(px(40.0))
        .px_6()
        .gap_2()
        .items_center()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .w(px(64.0))
                .flex_shrink_0()
                .child(leise(beschriftung, cx)),
        )
}

/// So lange ruht die Tastatur, bevor gesichert wird.
const PAUSE: Duration = Duration::from_millis(800);
/// Wer ohne Pause tippt, wird trotzdem so oft gesichert.
const SPAETESTENS: Duration = Duration::from_secs(5);
/// So lange Ruhe, bevor der Entwurf zum Server geht.
const PAUSE_SERVER: Duration = Duration::from_secs(10);

/// Was die Maske über ihren Entwurf weiss.
pub(crate) struct Entwurfsstand {
    pub id: String,
    /// Die letzte vergebene Zahl (`Kern::entwurf_speichern`).
    stand: i64,
    /// Der höchste Stand, dessen Sicherung der Kern bestätigt hat. Erst wenn
    /// er `stand` erreicht, ist gesichert, was zuletzt losgeschickt wurde.
    bestaetigt: i64,
    /// Was zuletzt gesichert wurde, am Anfang die Vorbelegung: Eine Antwort,
    /// in der niemand etwas geschrieben hat, ist kein Entwurf. `None` nach
    /// einem Fehler — dann gilt alles als ungesichert.
    gesichert: Option<Entwurfsinhalt>,
    /// Ob es ihn im Kern schon gibt.
    angelegt: bool,
    /// Dateien werden gerade gelesen. Jetzt zu senden hiesse: ohne sie.
    pub haengt_an: bool,
    /// Zählt die Änderungen an den Anhängen. Eine ältere Antwort des Kerns
    /// darf die neuere Liste nicht überschreiben.
    anhangstand: u64,
    ungesichert_seit: Option<Instant>,
    /// When the device last confirmed a save, as "HH:MM" for the header.
    saved_at: Option<String>,
    /// Warum die letzte Sicherung scheiterte — der Hinweis, wie er unten in
    /// der Maske steht.
    fehler: Option<String>,
    /// Der Stand, dessen Sicherung scheiterte.
    fehler_stand: i64,
    /// Ein früherer Versand brach ab, und ob die Mail draussen ist, steht
    /// nicht fest (Bug #1851): Zeitpunkt des Versuchs. Die Maske fragt.
    pub versand_unklar_seit: Option<i64>,
    /// Wird eine Uhr ersetzt, läuft die alte nicht mehr ab.
    _pause: Option<Task<()>>,
    _pause_server: Option<Task<()>>,
    _felder: Vec<Subscription>,
}

impl Entwurfsstand {
    pub(crate) fn neu(id: String) -> Self {
        Self {
            id,
            stand: 0,
            bestaetigt: 0,
            gesichert: None,
            angelegt: false,
            haengt_an: false,
            anhangstand: 0,
            ungesichert_seit: None,
            saved_at: None,
            fehler: None,
            fehler_stand: 0,
            versand_unklar_seit: None,
            _pause: None,
            _pause_server: None,
            _felder: Vec::new(),
        }
    }

    /// Für die Kopfzeile der Maske.
    pub(crate) fn anzeige(&self) -> Option<Anzeige> {
        if self.fehler.is_some() {
            return Some(Anzeige::NichtGesichert);
        }
        (self.angelegt
            && self.gesichert.is_some()
            && self.ungesichert_seit.is_none()
            && self.bestaetigt >= self.stand)
            .then_some(Anzeige::Gespeichert)
    }

    /// The time of the last confirmed save, for "Gespeichert · 03:42".
    pub(crate) fn saved_at(&self) -> Option<&str> {
        self.saved_at.as_deref()
    }

    /// Seit der letzten Sicherung getippt?
    fn ungesichert(&self) -> bool {
        self.ungesichert_seit.is_some()
    }

    /// Eine Eingabe. Gibt zurück, seit wann ungesichert ist, und ob erst
    /// seit eben — dann ändert sich die Anzeige.
    fn geaendert(&mut self, jetzt: Instant) -> (Instant, bool) {
        let neu = self.ungesichert_seit.is_none();
        (*self.ungesichert_seit.get_or_insert(jetzt), neu)
    }

    /// Die Pause ist vorbei. Der Stand für den Kern, oder `None`, wenn schon
    /// gesichert ist, was in der Maske steht.
    fn sicherung_beginnt(&mut self, inhalt: &Entwurfsinhalt) -> Option<i64> {
        self.ungesichert_seit = None;
        if self.gesichert.as_ref() == Some(inhalt) {
            return None;
        }
        self.stand += 1;
        self.gesichert = Some(inhalt.clone());
        Some(self.stand)
    }

    /// Der Kern hat geantwortet — auf `stand`, mit dem `inhalt` von damals.
    /// Die Antworten können sich überholen.
    fn sicherung_zurueck(&mut self, stand: i64, inhalt: Entwurfsinhalt, fehler: Option<String>) {
        match fehler {
            None => {
                self.angelegt = true;
                self.bestaetigt = self.bestaetigt.max(stand);
                if stand > self.fehler_stand {
                    self.fehler = None;
                }
                // Der zuletzt losgeschickte ist gesichert — auch wenn ein
                // älterer dazwischen scheiterte und `gesichert` leerte.
                if stand == self.stand {
                    self.gesichert = Some(inhalt);
                    self.saved_at = Some(chrono::Local::now().format("%H:%M").to_string());
                }
            }
            // Ein neuerer liegt schon: Der Kern behält den höheren Stand,
            // dieser Fehler hat nichts verloren.
            Some(_) if stand <= self.bestaetigt => {}
            Some(fehler) => {
                self.gesichert = None;
                self.fehler = Some(fehler);
                self.fehler_stand = stand;
            }
        }
    }
}

/// Was die Kopfzeile der Maske über den Entwurf sagt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Anzeige {
    Gespeichert,
    NichtGesichert,
}

impl Anzeige {
    pub(crate) fn text(self) -> &'static str {
        match self {
            Anzeige::Gespeichert => "Entwurf gespeichert",
            Anzeige::NichtGesichert => "Entwurf nicht gesichert",
        }
    }
}

impl Schreibmaske {
    /// Ab hier zählt jede Eingabe. Was jetzt in den Feldern steht, gilt als
    /// Vorbelegung.
    pub(crate) fn beobachten(&mut self, window: &mut Window, cx: &mut Context<Postfach>) {
        self.entwurf.gesichert = Some(self.inhalt(cx));
        let mut felder: Vec<Subscription> =
            [&self.an, &self.kopie, &self.blindkopie, &self.betreff]
                .into_iter()
                .map(|feld| {
                    cx.subscribe_in(
                        feld,
                        window,
                        |dies, _, ereignis, window, cx| match ereignis {
                            InputEvent::Change => dies.entwurf_geaendert(window, cx),
                            InputEvent::PressEnter {
                                secondary: true, ..
                            } => dies.schreiben_senden(window, cx),
                            _ => {}
                        },
                    )
                })
                .collect();
        felder.push(
            cx.subscribe_in(
                &self.text,
                window,
                |dies, _, ereignis, window, cx| match ereignis {
                    Schreibereignis::Geaendert => dies.entwurf_geaendert(window, cx),
                    Schreibereignis::Hinweis(hinweis) => {
                        dies.hinweis = Some(hinweis.clone());
                        cx.notify();
                    }
                },
            ),
        );
        self.entwurf._felder = felder;
    }

    pub(crate) fn inhalt(&self, cx: &App) -> Entwurfsinhalt {
        let feld = self.text.read(cx);
        Entwurfsinhalt {
            konto_id: self.konto_id.clone(),
            art: self.art,
            bezug_nachricht_id: self.bezug.clone(),
            an: self.an.read(cx).value().to_string(),
            kopie: self.kopie.read(cx).value().to_string(),
            blindkopie: self.blindkopie.read(cx).value().to_string(),
            betreff: self.betreff.read(cx).value().to_string(),
            text: feld.dokument().als_text(),
            mit_signatur: self.mit_signatur,
            dokument: (!feld.ist_nur_text()).then(|| feld.dokument().clone()),
        }
    }

    fn leer(&self, inhalt: &Entwurfsinhalt) -> bool {
        self.anhaenge.is_empty()
            && !self.entwurf.haengt_an
            && [
                &inhalt.an,
                &inhalt.kopie,
                &inhalt.blindkopie,
                &inhalt.betreff,
            ]
            .iter()
            .all(|feld| feld.trim().is_empty())
            && ohne_eigenen_text(inhalt.art, &inhalt.text)
    }
}

impl Postfach {
    /// Das Textfeld der Maske mit dem Schalter „Formatiert / Nur Text“.
    pub(crate) fn schreibfeld_in_maske(
        &self,
        maske: &Schreibmaske,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let nur_text = maske.text.read(cx).ist_nur_text();
        let feld = maske.text.clone();
        v_flex()
            .gap_1()
            .child(
                h_flex().justify_end().child(
                    Button::new("schreibweise")
                        .ghost()
                        .xsmall()
                        .label(if nur_text {
                            "Formatiert schreiben"
                        } else {
                            "Nur Text"
                        })
                        .tooltip(if nur_text {
                            "Mit Formatierung, Listen, Verweisen und Bildern"
                        } else {
                            "Ohne Formatierung — die Mail geht als reiner Text"
                        })
                        .on_click(cx.listener(move |_, _, _, cx| {
                            feld.update(cx, |feld, cx| feld.nur_text_setzen(!nur_text, cx));
                        })),
                ),
            )
            .child(
                div()
                    .h(px(420.0))
                    .w_full()
                    .rounded_md()
                    .border_1()
                    .border_color(cx.theme().input)
                    .bg(cx.theme().background)
                    .overflow_hidden()
                    .child(maske.text.clone()),
            )
            .into_any_element()
    }
}

/// Nichts geschrieben. In einer neuen Mail zählt auch die Signatur allein
/// nicht; in einer Antwort steht darunter noch das Zitat.
pub(crate) fn ohne_eigenen_text(art: Schreibart, text: &str) -> bool {
    let text = text.trim();
    text.is_empty() || (art == Schreibart::Neu && text.starts_with("-- \n"))
}

/// Womit das Textfeld beginnt. Oben bleibt Platz zum Schreiben, darunter die
/// Signatur, bei Antworten zuletzt das Zitat — über ihm, weil der eigene
/// Text dort steht und die Signatur zu ihm gehört.
pub(crate) fn vorbelegung(signatur: Option<&str>, zitat: Option<&str>) -> String {
    signatur
        .into_iter()
        .chain(zitat)
        .map(|teil| format!("\n\n{teil}"))
        .collect()
}

impl Postfach {
    pub(crate) fn ist_entwuerfe(&self, ordner_id: &str) -> bool {
        self.ordner
            .iter()
            .any(|ordner| ordner.id == ordner_id && ordner.rolle == Ordnerrolle::Entwuerfe)
    }

    /// Zeigt die Liste gerade den Ordner „Entwürfe"?
    pub(crate) fn entwuerfe_gewaehlt(&self) -> bool {
        self.gewaehlter_ordner
            .as_deref()
            .is_some_and(|id| self.ist_entwuerfe(id))
    }

    fn wird_gesendet(&self) -> bool {
        self.schreiben.as_ref().is_some_and(|maske| maske.laeuft)
    }

    fn maske_mit(&mut self, entwurf_id: &str) -> Option<&mut Schreibmaske> {
        self.schreiben
            .as_mut()
            .filter(|maske| maske.entwurf.id == entwurf_id)
    }

    /// Nach jeder Eingabe in der Maske.
    pub(crate) fn entwurf_geaendert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(maske) = self.schreiben.as_mut() else {
            return;
        };
        let (seit, neu) = maske.entwurf.geaendert(Instant::now());
        // „Entwurf gespeichert“ stimmt ab jetzt nicht mehr.
        if neu {
            cx.notify();
        }
        let warten = PAUSE.min(SPAETESTENS.saturating_sub(seit.elapsed()));
        let uhr = cx.background_executor().timer(warten);
        maske.entwurf._pause = Some(cx.spawn_in(window, async move |dies, cx| {
            uhr.await;
            dies.update_in(cx, |dies, window, cx| dies.entwurf_sichern(window, cx))
                .ok();
        }));
    }

    /// Das Senden scheiterte, die Maske bleibt. Gesichert wurde davor; neu
    /// zu sichern ist nur, was währenddessen getippt wurde. Sonst bliebe
    /// „Entwurf gespeichert“ eine Pause lang weg, obwohl alles liegt.
    pub(crate) fn nach_gescheitertem_senden(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .schreiben
            .as_ref()
            .is_some_and(|maske| maske.entwurf.ungesichert())
        {
            self.entwurf_geaendert(window, cx);
        }
    }

    /// Sichert auf dieses Gerät, im Hintergrund.
    fn entwurf_sichern(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(maske)) = (self.kern.clone(), self.schreiben.as_mut()) else {
            return;
        };
        // Beim Senden ist schon gesichert; scheitert es, geht es hier weiter.
        if maske.laeuft {
            return;
        }
        let inhalt = maske.inhalt(cx);
        let Some(stand) = maske.entwurf.sicherung_beginnt(&inhalt) else {
            cx.notify();
            return;
        };
        // Bilder im Text liegen beim Entwurf, nicht im Dokument.
        let bilder = maske.text.update(cx, |feld, _| feld.neue_bilder_nehmen());
        let zurueck = bilder.clone();
        let feld = maske.text.clone();
        let id = maske.entwurf.id.clone();
        let damals = inhalt.clone();
        let anhangstand = maske.entwurf.anhangstand;
        let angefragt = id.clone();
        // Bug #1852: Einmal fehlte „Entwurf gespeichert“, nicht nachstellbar.
        // Die Dauer bis zur Antwort steht im Protokoll, damit das nächste
        // Mal zu sehen ist, ob die Antwort spät kam oder nur nicht gezeichnet
        // wurde.
        let losgeschickt = Instant::now();
        self.im_kern(
            window,
            cx,
            async move {
                let anhaenge = kern.entwurf_speichern(id.clone(), stand, inhalt).await?;
                if !bilder.is_empty() {
                    kern.entwurf_bilder_ablegen(id, bilder).await?;
                }
                Ok::<_, mail_core::Fehler>(anhaenge)
            },
            move |dies, ergebnis, window, cx| {
                if ergebnis.is_err() {
                    feld.update(cx, |feld, _| feld.bilder_zurueckgeben(&zurueck));
                }
                tracing::debug!(
                    entwurf = %angefragt,
                    stand,
                    dauer_ms = losgeschickt.elapsed().as_millis() as u64,
                    erfolg = ergebnis.is_ok(),
                    "Sicherung zurück"
                );
                let Some(maske) = dies.maske_mit(&angefragt) else {
                    tracing::debug!(entwurf = %angefragt, "Sicherung zurück, Maske schon zu");
                    return;
                };
                let hinweis = ergebnis
                    .as_ref()
                    .err()
                    .map(|fehler| format!("Der Entwurf ließ sich nicht sichern: {fehler}"));
                let vorher = maske.entwurf.fehler.clone();
                maske.entwurf.sicherung_zurueck(stand, damals, hinweis);
                let nachher = maske.entwurf.fehler.clone();
                match ergebnis {
                    Ok(anhaenge) => {
                        if maske.entwurf.anhangstand == anhangstand {
                            maske.anhaenge = anhaenge;
                        }
                        dies.entwurf_bald_zum_server(window, cx);
                        if dies.entwuerfe_gewaehlt() {
                            dies.liste_nachladen(window, cx);
                        }
                    }
                    Err(fehler) => tracing::error!(%fehler, stand, "Entwurf nicht gesichert"),
                }
                dies.fehlerhinweis_nachziehen(vorher, nachher);
            },
        );
    }

    /// Sichert sofort und wartet darauf — vor allem, was die Maske schliesst
    /// oder auf ihrem Entwurf aufbaut. Ohne Netz, ein Schreibvorgang in der
    /// Datenbank; und nur so ist sicher, dass der Text liegt, BEVOR die
    /// Maske ihn loslässt.
    ///
    /// `anlegen`: auch, wenn sich nichts geändert hat.
    fn entwurf_jetzt_sichern(&mut self, anlegen: bool, cx: &mut Context<Self>) -> bool {
        let (Some(kern), Some(maske)) = (self.kern.clone(), self.schreiben.as_mut()) else {
            return true;
        };
        let inhalt = maske.inhalt(cx);
        maske.entwurf._pause = None;
        maske.entwurf.ungesichert_seit = None;
        let bilder = maske.text.update(cx, |feld, _| feld.neue_bilder_nehmen());
        let unveraendert = maske.entwurf.gesichert.as_ref() == Some(&inhalt) && bilder.is_empty();
        if unveraendert && (maske.entwurf.angelegt || !anlegen) && maske.entwurf.stand_liegt() {
            return true;
        }
        maske.entwurf.stand += 1;
        let id = maske.entwurf.id.clone();
        let stand = maske.entwurf.stand;
        let damals = inhalt.clone();
        let zurueck = bilder.clone();
        let gesichert = self.laufzeit.block_on({
            let inhalt = inhalt.clone();
            async move {
                let anhaenge = kern.entwurf_speichern(id.clone(), stand, inhalt).await?;
                if !bilder.is_empty() {
                    kern.entwurf_bilder_ablegen(id, bilder).await?;
                }
                Ok::<_, mail_core::Fehler>(anhaenge)
            }
        });
        if gesichert.is_err() {
            maske
                .text
                .update(cx, |feld, _| feld.bilder_zurueckgeben(&zurueck));
        }
        let vorher = maske.entwurf.fehler.clone();
        let hinweis = gesichert
            .as_ref()
            .err()
            .map(|fehler| format!("Der Entwurf ließ sich nicht sichern: {fehler}"));
        maske.entwurf.sicherung_zurueck(stand, damals, hinweis);
        let nachher = maske.entwurf.fehler.clone();
        let ok = match gesichert {
            Ok(anhaenge) => {
                maske.anhaenge = anhaenge;
                true
            }
            Err(fehler) => {
                tracing::error!(%fehler, stand, "Entwurf nicht gesichert");
                false
            }
        };
        self.fehlerhinweis_nachziehen(vorher, nachher);
        cx.notify();
        ok
    }

    /// Der Hinweis unten in der Maske folgt dem Fehler der Sicherung: Ein
    /// neuer steht dort, und einen, den eine spätere Sicherung erledigt hat,
    /// nimmt sie wieder weg — sofern dort nicht längst etwas anderes steht.
    fn fehlerhinweis_nachziehen(&mut self, vorher: Option<String>, nachher: Option<String>) {
        if nachher == vorher {
            return;
        }
        match nachher {
            Some(neu) => self.hinweis = Some(neu),
            None => {
                if self.hinweis == vorher {
                    self.hinweis = None;
                }
            }
        }
    }

    fn entwurf_bald_zum_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(maske) = self.schreiben.as_mut() else {
            return;
        };
        let konto_id = maske.konto_id.clone();
        let uhr = cx.background_executor().timer(PAUSE_SERVER);
        maske.entwurf._pause_server = Some(cx.spawn_in(window, async move |dies, cx| {
            uhr.await;
            dies.update_in(cx, |dies, window, cx| {
                dies.entwuerfe_zum_server(konto_id, window, cx)
            })
            .ok();
        }));
    }

    /// Bringt die Entwürfe des Kontos zum Server. Scheitert das, ist nichts
    /// verloren und nichts zu melden: Der Text liegt hier, und jeder
    /// Abgleich versucht es wieder.
    pub(crate) fn entwuerfe_zum_server(
        &mut self,
        konto_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(kern) = self.kern.clone() else {
            return;
        };
        // Hat der Server noch keinen solchen Ordner, legt der Kern ihn jetzt
        // an; dann muss er auch in die Seitenleiste.
        let ordner_fehlt = self.gewaehltes_konto.as_deref() == Some(konto_id.as_str())
            && !self.ordner.is_empty()
            && !self
                .ordner
                .iter()
                .any(|ordner| ordner.rolle == Ordnerrolle::Entwuerfe);
        let angefragt = konto_id.clone();
        self.im_kern(
            window,
            cx,
            async move {
                kern.entwuerfe_abgleichen(konto_id.clone()).await?;
                if ordner_fehlt {
                    return kern.ordner(konto_id).await.map(Some);
                }
                Ok(None)
            },
            move |dies, ergebnis, window, cx| match ergebnis {
                Ok(ordner) => {
                    if let Some(ordner) = ordner
                        && dies.gewaehltes_konto.as_deref() == Some(angefragt.as_str())
                    {
                        dies.ordner = ordner;
                    }
                    if dies.entwuerfe_gewaehlt() {
                        dies.liste_nachladen(window, cx);
                    }
                }
                Err(fehler) => tracing::warn!(%fehler, "Entwürfe noch nicht beim Server"),
            },
        );
    }

    /// Legt die offene Maske weg. Was darin steht, liegt danach in
    /// „Entwürfe" — ohne Rückfrage. `false`, wenn die Maske offen bleiben
    /// muss: Es wird gerade gesendet, oder das Sichern scheiterte.
    /// Opens the Cc (`kopie`) or Bcc row and puts the cursor there.
    pub(crate) fn kopfzeile_zeigen(
        &mut self,
        kopie: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(maske) = self.schreiben.as_mut() else {
            return;
        };
        let feld = if kopie {
            maske.show_cc = true;
            maske.kopie.clone()
        } else {
            maske.show_bcc = true;
            maske.blindkopie.clone()
        };
        feld.update(cx, |feld, cx| feld.focus(window, cx));
        cx.notify();
    }

    pub(crate) fn schreiben_schliessen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(maske) = self.schreiben.as_ref() else {
            return true;
        };
        if maske.laeuft {
            return false;
        }
        if maske.leer(&maske.inhalt(cx)) {
            self.schreiben_verwerfen(window, cx);
            return true;
        }
        if !self.entwurf_jetzt_sichern(false, cx) {
            return false;
        }
        let Some(maske) = self.schreiben.take() else {
            return true;
        };
        self.hinweis = None;
        cx.notify();
        if maske.entwurf.angelegt {
            if self.entwuerfe_gewaehlt() {
                self.liste_nachladen(window, cx);
            }
            self.entwuerfe_zum_server(maske.konto_id, window, cx);
        }
        true
    }

    /// Das Fenster geht zu. Nur sichern; zum Server bringt es der nächste
    /// Start. Geht das Sichern schief, bleibt das Fenster einmal offen und
    /// zeigt warum — beim zweiten Mal geht es zu, sonst käme man nie heraus.
    pub(crate) fn fenster_schliessen(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(maske) = self.schreiben.as_ref() else {
            return true;
        };
        let schon_gewarnt = maske.entwurf.gesichert.is_none();
        maske.laeuft
            || maske.leer(&maske.inhalt(cx))
            || self.entwurf_jetzt_sichern(false, cx)
            || schon_gewarnt
    }

    /// Nicht während des Sendens: Die Mail ginge trotzdem hinaus.
    pub(crate) fn schreiben_verwerfen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wird_gesendet() {
            return;
        }
        let (Some(kern), Some(maske)) = (self.kern.clone(), self.schreiben.take()) else {
            return;
        };
        self.hinweis = None;
        cx.notify();
        let konto_id = maske.konto_id.clone();
        // Auch ohne angelegten Entwurf: Eine Sicherung kann noch unterwegs
        // sein, und die soll ihn nicht nachträglich wieder anlegen.
        self.im_kern(
            window,
            cx,
            async move { kern.entwurf_verwerfen(maske.entwurf.id.clone()).await },
            move |dies, ergebnis, window, cx| match ergebnis {
                Ok(()) => {
                    if dies.entwuerfe_gewaehlt() {
                        dies.liste_nachladen(window, cx);
                    }
                    dies.entwuerfe_zum_server(konto_id, window, cx);
                }
                Err(fehler) => {
                    dies.hinweis = Some(format!("Der Entwurf ließ sich nicht verwerfen: {fehler}"))
                }
            },
        );
    }

    /// Vor dem Senden: Was in der Maske steht, muss im Entwurf stehen, denn
    /// der wird gesendet. `None`, wenn es nicht losgehen kann.
    pub(crate) fn entwurf_zum_senden(&mut self, cx: &mut Context<Self>) -> Option<String> {
        if !self.entwurf_jetzt_sichern(true, cx) {
            return None;
        }
        Some(self.schreiben.as_ref()?.entwurf.id.clone())
    }

    /// Hängt Dateien an. Der Entwurf wird dafür angelegt, falls es ihn noch
    /// nicht gibt — auch wer die Maske währenddessen schliesst, findet sie
    /// danach in „Entwürfe".
    pub(crate) fn dateien_anhaengen(
        &mut self,
        pfade: Vec<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if pfade.is_empty() || self.wird_gesendet() || !self.entwurf_jetzt_sichern(true, cx) {
            return;
        }
        let (Some(kern), Some(maske)) = (self.kern.clone(), self.schreiben.as_mut()) else {
            return;
        };
        maske.entwurf.haengt_an = true;
        maske.entwurf.anhangstand += 1;
        let id = maske.entwurf.id.clone();
        let konto_id = maske.konto_id.clone();
        self.hinweis = None;
        cx.notify();
        let angefragt = id.clone();
        self.im_kern(
            window,
            cx,
            async move {
                let (dateien, mut fehler) =
                    tokio::task::spawn_blocking(move || dateien_lesen(&pfade))
                        .await
                        .unwrap_or_else(|grund| (Vec::new(), vec![grund.to_string()]));
                let anhaenge = match dateien.is_empty() {
                    true => None,
                    false => match kern.entwurf_anhaengen(id, dateien).await {
                        Ok(anhaenge) => Some(anhaenge),
                        Err(grund) => {
                            fehler.push(grund.to_string());
                            None
                        }
                    },
                };
                (anhaenge, fehler)
            },
            move |dies, (anhaenge, fehler), window, cx| {
                if !fehler.is_empty() {
                    dies.hinweis = Some(fehler.join(" "));
                }
                if let Some(maske) = dies.maske_mit(&angefragt) {
                    maske.entwurf.haengt_an = false;
                    if let Some(anhaenge) = anhaenge {
                        maske.anhaenge = anhaenge;
                    }
                    dies.entwurf_bald_zum_server(window, cx);
                } else {
                    dies.entwuerfe_zum_server(konto_id, window, cx);
                }
            },
        );
    }

    /// Nimmt einen Anhang heraus, auch einen weitergeleiteten.
    pub(crate) fn anhang_entfernen(
        &mut self,
        stelle: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gemeint = |maske: &Schreibmaske| {
            maske
                .anhaenge
                .get(stelle)
                .map(|anhang| (anhang.id.clone(), anhang.dateiname.clone()))
        };
        let Some((_, name)) = self.schreiben.as_ref().and_then(gemeint) else {
            return;
        };
        if self.wird_gesendet() {
            return;
        }
        // Vor dem ersten Sichern tragen die Anhänge einer Weiterleitung noch
        // die Kennung des Originals; danach an derselben Stelle die eigene.
        if !self.entwurf_jetzt_sichern(true, cx) {
            return;
        }
        let Some((anhang_id, _)) = self
            .schreiben
            .as_ref()
            .and_then(gemeint)
            .filter(|(_, jetzt)| *jetzt == name)
        else {
            return;
        };
        let (Some(kern), Some(maske)) = (self.kern.clone(), self.schreiben.as_mut()) else {
            return;
        };
        maske.entwurf.anhangstand += 1;
        let id = maske.entwurf.id.clone();
        let angefragt = id.clone();
        self.hinweis = None;
        self.im_kern(
            window,
            cx,
            async move { kern.entwurf_anhang_entfernen(id, anhang_id).await },
            move |dies, ergebnis, window, cx| match ergebnis {
                Ok(anhaenge) => {
                    if let Some(maske) = dies.maske_mit(&angefragt) {
                        maske.anhaenge = anhaenge;
                        dies.entwurf_bald_zum_server(window, cx);
                    }
                }
                Err(fehler) => dies.hinweis = Some(fehler.to_string()),
            },
        );
    }

    /// Öffnet eine Zeile aus „Entwürfe" zum Weiterschreiben — statt sie als
    /// Gespräch zu zeigen.
    pub(crate) fn entwurf_oeffnen(
        &mut self,
        kern: Arc<Kern>,
        ordner_id: String,
        schluessel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.zurueck(cx);
        self.hinweis = None;
        self.im_kern(
            window,
            cx,
            async move { kern.entwurf_oeffnen(ordner_id, schluessel).await },
            |dies, ergebnis, window, cx| match ergebnis {
                // Inzwischen eine andere Maske? Dann gilt die.
                Ok(_) if dies.schreiben.is_some() => {}
                Ok(entwurf) => {
                    if entwurf.verliert_formatierung {
                        dies.hinweis = Some(
                            "Dieser Entwurf kam mit Formatierung aus einem anderen Programm. \
                             Schreibst du hier weiter, bleibt davon nur der Text."
                                .to_owned(),
                        );
                    }
                    let konto_id = entwurf.inhalt.konto_id.clone();
                    dies.schreiben = Some(Schreibmaske::aus_entwurf(entwurf, window, cx));
                    dies.signatur_laden(konto_id, window, cx);
                    // Ein fremder ist jetzt ein eigener und hat damit eine
                    // neue Kennung in der Liste.
                    if dies.entwuerfe_gewaehlt() {
                        dies.liste_nachladen(window, cx);
                    }
                }
                Err(fehler) => {
                    dies.hinweis = Some(fehler.to_string());
                    // Anderswo gesendet oder gelöscht: Die Zeile ist veraltet.
                    if dies.entwuerfe_gewaehlt() {
                        dies.liste_nachladen(window, cx);
                    }
                }
            },
        );
    }

    /// Über der Maske, wenn ein früherer Versand abbrach: Die Person
    /// entscheidet — „Trotzdem senden“ oder „Als gesendet behandeln“. Der
    /// Kern sendet so einen Entwurf nicht noch einmal von sich aus.
    pub(crate) fn versand_hinweis(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let maske = self.schreiben.as_ref()?;
        let seit = maske.entwurf.versand_unklar_seit?;
        let text = format!(
            "Ob die Mail rausging, ist unklar — in „Gesendet“ nicht gefunden. \
             Beim Senden am {} brach die App ab.",
            zeitpunkt_lang(seit)
        );
        Some(
            v_flex()
                .gap_2()
                .p_3()
                .rounded_md()
                .border_1()
                .border_color(cx.theme().warning)
                .bg(cx.theme().warning.opacity(0.08))
                .child(div().text_sm().child(text))
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("versand-trotzdem")
                                .small()
                                .label("Trotzdem senden")
                                .on_click(cx.listener(|dies, _, window, cx| {
                                    dies.versand_klaeren(false, window, cx)
                                })),
                        )
                        .child(
                            Button::new("versand-als-gesendet")
                                .small()
                                .label("Als gesendet behandeln")
                                .on_click(cx.listener(|dies, _, window, cx| {
                                    dies.versand_klaeren(true, window, cx)
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn versand_klaeren(&mut self, gesendet: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(kern), Some(maske)) = (self.kern.clone(), self.schreiben.as_ref()) else {
            return;
        };
        if maske.laeuft {
            return;
        }
        let id = maske.entwurf.id.clone();
        let konto_id = maske.konto_id.clone();
        let angefragt = id.clone();
        self.hinweis = None;
        self.im_kern(
            window,
            cx,
            async move { kern.entwurf_versand_klaeren(id, gesendet).await },
            move |dies, ergebnis, window, cx| match ergebnis {
                Ok(()) if gesendet => {
                    if dies.maske_mit(&angefragt).is_some() {
                        dies.schreiben = None;
                    }
                    dies.hinweis = Some("Als gesendet abgelegt.".to_owned());
                    if dies.entwuerfe_gewaehlt() {
                        dies.liste_nachladen(window, cx);
                    }
                    dies.entwuerfe_zum_server(konto_id, window, cx);
                }
                // „Trotzdem senden“: ausdrücklich gewollt, also gleich los.
                Ok(()) => {
                    if let Some(maske) = dies.maske_mit(&angefragt) {
                        maske.entwurf.versand_unklar_seit = None;
                        dies.schreiben_senden(window, cx);
                    }
                }
                Err(fehler) => dies.hinweis = Some(fehler.to_string()),
            },
        );
    }

    /// Gehört diese Zeile der Liste zur offenen Maske?
    pub(crate) fn zeile_ist_maske(&self, thread_id: &str) -> bool {
        self.schreiben.as_ref().is_some_and(|maske| {
            thread_id.strip_prefix("entwurf:") == Some(maske.entwurf.id.as_str())
        })
    }
}

impl Entwurfsstand {
    /// Ein im Hintergrund gesicherter Stand kann noch unterwegs sein; dann
    /// wird vor dem Schliessen lieber noch einmal gesichert.
    fn stand_liegt(&self) -> bool {
        self.angelegt || self.stand == 0
    }

    pub(crate) fn aus(entwurf: &Entwurf) -> Self {
        Self {
            stand: entwurf.stand,
            bestaetigt: entwurf.stand,
            angelegt: true,
            versand_unklar_seit: entwurf.versand_unklar_seit,
            ..Self::neu(entwurf.id.clone())
        }
    }
}

#[cfg(test)]
mod tests {
    // Nicht `super::*`: Darin steckt GPUIs eigenes `test`.
    use super::{
        Anzeige, Entwurfsinhalt, Entwurfsstand, Instant, Schreibart, ohne_eigenen_text, vorbelegung,
    };

    fn inhalt(text: &str) -> Entwurfsinhalt {
        Entwurfsinhalt {
            konto_id: "k".into(),
            art: Schreibart::Neu,
            bezug_nachricht_id: None,
            an: "a@b.de".into(),
            kopie: String::new(),
            blindkopie: String::new(),
            betreff: "B".into(),
            text: text.into(),
            mit_signatur: false,
            dokument: None,
        }
    }

    /// Bug #1852: Wann „Entwurf gespeichert“ steht — in der Reihenfolge,
    /// in der `entwurf_geaendert` und `entwurf_sichern` den Stand ändern.
    #[test]
    fn die_anzeige_folgt_dem_sichern_einer_neuen_mail() {
        let mut stand = Entwurfsstand::neu("e".into());
        // Maske offen, Vorbelegung gemerkt: nichts gesichert, nichts gezeigt.
        stand.gesichert = Some(inhalt(""));
        assert_eq!(stand.anzeige(), None);
        // Getippt.
        stand.ungesichert_seit = Some(Instant::now());
        assert_eq!(stand.anzeige(), None);
        // Pause vorbei, Sicherung unterwegs: noch nicht angelegt.
        stand.ungesichert_seit = None;
        stand.gesichert = Some(inhalt("Hallo"));
        assert_eq!(stand.anzeige(), None);
        // Antwort da.
        stand.angelegt = true;
        assert_eq!(stand.anzeige(), Some(Anzeige::Gespeichert));
        // Weitergetippt: weg, bis die nächste Sicherung beginnt.
        stand.ungesichert_seit = Some(Instant::now());
        assert_eq!(stand.anzeige(), None);
        stand.ungesichert_seit = None;
        assert_eq!(stand.anzeige(), Some(Anzeige::Gespeichert));
        // Fehler beim Sichern: nicht behaupten, es sei gesichert.
        stand.gesichert = None;
        assert_eq!(stand.anzeige(), None);
    }

    /// Eine Maske, deren erste Sicherung bestätigt ist.
    fn gesichert_mit(text: &str) -> Entwurfsstand {
        let mut stand = Entwurfsstand::neu("e".into());
        stand.gesichert = Some(inhalt(""));
        stand.geaendert(Instant::now());
        let erster = stand.sicherung_beginnt(&inhalt(text)).unwrap();
        stand.sicherung_zurueck(erster, inhalt(text), None);
        assert_eq!(stand.anzeige(), Some(Anzeige::Gespeichert));
        stand
    }

    /// Bug #1852, Lücke 1: Scheitert die Sicherung, steht das in der
    /// Kopfzeile — der Hinweis unten liegt unter dem Textfeld und ist ohne
    /// Scrollen nicht zu sehen. Gelingt eine spätere, ist er weg.
    #[test]
    fn eine_gescheiterte_sicherung_steht_in_der_kopfzeile_bis_eine_spaetere_gelingt() {
        let mut stand = gesichert_mit("Hallo");
        stand.geaendert(Instant::now());
        let zweiter = stand.sicherung_beginnt(&inhalt("Hallo Welt")).unwrap();
        stand.sicherung_zurueck(zweiter, inhalt("Hallo Welt"), Some("voll".into()));
        assert_eq!(stand.anzeige(), Some(Anzeige::NichtGesichert));
        // Weitergetippt: ungesichert bleibt ungesichert.
        stand.geaendert(Instant::now());
        assert_eq!(stand.anzeige(), Some(Anzeige::NichtGesichert));
        let dritter = stand.sicherung_beginnt(&inhalt("Hallo Welt!")).unwrap();
        stand.sicherung_zurueck(dritter, inhalt("Hallo Welt!"), None);
        assert_eq!(stand.anzeige(), Some(Anzeige::Gespeichert));
    }

    /// Bug #1852, Lücke 4: Die Antworten überholen sich. Kommt der Fehler
    /// eines älteren Stands nach dem Erfolg des neueren, ist der Entwurf
    /// trotzdem gesichert — der Kern hält den höheren Stand.
    #[test]
    fn ein_spaeter_fehler_eines_aelteren_stands_nimmt_die_anzeige_nicht_weg() {
        let mut stand = gesichert_mit("A");
        stand.geaendert(Instant::now());
        let alt = stand.sicherung_beginnt(&inhalt("AB")).unwrap();
        stand.geaendert(Instant::now());
        let neu = stand.sicherung_beginnt(&inhalt("ABC")).unwrap();
        stand.sicherung_zurueck(neu, inhalt("ABC"), None);
        stand.sicherung_zurueck(alt, inhalt("AB"), Some("gesperrt".into()));
        assert_eq!(stand.anzeige(), Some(Anzeige::Gespeichert));
        // Und nichts gilt als ungesichert: Dieselbe Eingabe sichert nicht neu.
        assert_eq!(stand.sicherung_beginnt(&inhalt("ABC")), None);
    }

    /// Lücke 4, andersherum: Der ältere scheitert zuerst, der neuere ist noch
    /// unterwegs und gelingt dann. Gesichert ist der neuere — die Anzeige
    /// kommt zurück, ohne dass noch einmal getippt wird.
    #[test]
    fn der_erfolg_des_neueren_stands_bringt_die_anzeige_nach_einem_fehler_zurueck() {
        let mut stand = gesichert_mit("A");
        stand.geaendert(Instant::now());
        let alt = stand.sicherung_beginnt(&inhalt("AB")).unwrap();
        stand.geaendert(Instant::now());
        let neu = stand.sicherung_beginnt(&inhalt("ABC")).unwrap();
        stand.sicherung_zurueck(alt, inhalt("AB"), Some("gesperrt".into()));
        assert_eq!(stand.anzeige(), Some(Anzeige::NichtGesichert));
        stand.sicherung_zurueck(neu, inhalt("ABC"), None);
        assert_eq!(stand.anzeige(), Some(Anzeige::Gespeichert));
        assert_eq!(stand.sicherung_beginnt(&inhalt("ABC")), None);
    }

    /// Lücke 4, dritter Fall: Ein später Erfolg eines älteren Stands sagt
    /// nichts über den neueren. Solange dessen Antwort fehlt, steht nicht
    /// „gespeichert"; scheitert er, steht „nicht gesichert".
    #[test]
    fn ein_spaeter_erfolg_eines_aelteren_stands_behauptet_nichts_ueber_den_neueren() {
        let mut stand = gesichert_mit("A");
        stand.geaendert(Instant::now());
        let alt = stand.sicherung_beginnt(&inhalt("AB")).unwrap();
        stand.geaendert(Instant::now());
        let neu = stand.sicherung_beginnt(&inhalt("ABC")).unwrap();
        stand.sicherung_zurueck(alt, inhalt("AB"), None);
        assert_eq!(stand.anzeige(), None);
        stand.sicherung_zurueck(neu, inhalt("ABC"), Some("voll".into()));
        assert_eq!(stand.anzeige(), Some(Anzeige::NichtGesichert));
        // Der neuere ist nicht gesichert: Er wird beim nächsten Mal wieder versucht.
        assert_eq!(stand.sicherung_beginnt(&inhalt("ABC")), Some(neu + 1));
    }

    /// Lücke 3: Die erste Eingabe nach einer Sicherung meldet, dass sich die
    /// Anzeige ändert — sonst steht „gespeichert" beim Tippen weiter, bis
    /// irgendetwas anderes neu zeichnet. Weitere Eingaben melden nichts.
    #[test]
    fn die_erste_eingabe_nach_dem_sichern_aendert_die_anzeige() {
        let mut stand = gesichert_mit("A");
        let (_, neu) = stand.geaendert(Instant::now());
        assert!(neu);
        assert_eq!(stand.anzeige(), None);
        let (_, neu) = stand.geaendert(Instant::now());
        assert!(!neu);
    }

    /// Lücke 2 (Senden läuft): `entwurf_sichern` kehrt dann vorher zurück,
    /// der Stand bleibt ungesichert, bis das Senden scheitert und
    /// `entwurf_geaendert` neu sichert. Was der Stand dabei tun muss: die
    /// alte Zeit behalten, damit SPAETESTENS gleich greift.
    #[test]
    fn waehrend_des_sendens_getippt_bleibt_ungesichert_mit_der_ersten_zeit() {
        let mut stand = gesichert_mit("A");
        let frueh = Instant::now();
        stand.geaendert(frueh);
        let (seit, neu) = stand.geaendert(Instant::now());
        assert_eq!((seit, neu), (frueh, false));
        assert_eq!(stand.anzeige(), None);
        assert!(stand.ungesichert());
        // Senden gescheitert, Pause vorbei: Was getippt wurde, geht in den Kern.
        assert!(stand.sicherung_beginnt(&inhalt("A und mehr")).is_some());
    }

    /// Lücke 2, andersherum: Nichts getippt, während gesendet wurde. Nach
    /// dem Scheitern ist nichts ungesichert — die Anzeige bleibt stehen.
    #[test]
    fn ohne_eingabe_beim_senden_bleibt_die_anzeige_nach_dem_scheitern() {
        let stand = gesichert_mit("A");
        assert!(!stand.ungesichert());
        assert_eq!(stand.anzeige(), Some(Anzeige::Gespeichert));
    }

    #[test]
    fn die_signatur_steht_ueber_dem_zitat() {
        assert_eq!(vorbelegung(None, None), "");
        assert_eq!(vorbelegung(Some("-- \nB"), None), "\n\n-- \nB");
        assert_eq!(vorbelegung(None, Some("> x")), "\n\n> x");
        assert_eq!(
            vorbelegung(Some("-- \nB"), Some("> x")),
            "\n\n-- \nB\n\n> x"
        );
    }

    #[test]
    fn die_signatur_allein_ist_keine_nachricht() {
        assert!(ohne_eigenen_text(Schreibart::Neu, "\n\n-- \nBastian"));
        assert!(ohne_eigenen_text(Schreibart::Antworten, " \n"));
        assert!(!ohne_eigenen_text(Schreibart::Neu, "Hallo\n\n-- \nBastian"));
        // Darunter steht das Zitat; das war schon immer erlaubt.
        assert!(!ohne_eigenen_text(
            Schreibart::Antworten,
            "\n\n-- \nB\n\n> x"
        ));
    }
}
