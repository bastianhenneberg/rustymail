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
use gpui_kit::component::input::InputEvent;
use gpui_kit::component::{ActiveTheme, Sizable, h_flex, v_flex};
use gpui_kit::*;
use mail_core::{Entwurf, Entwurfsinhalt, Kern, Ordnerrolle, Schreibart, ThreadZeile};

use crate::editor::Schreibereignis;
use crate::{Postfach, Schreibmaske, dateien_lesen, zeitpunkt_lang};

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
            gesichert: None,
            angelegt: false,
            haengt_an: false,
            anhangstand: 0,
            ungesichert_seit: None,
            versand_unklar_seit: None,
            _pause: None,
            _pause_server: None,
            _felder: Vec::new(),
        }
    }

    /// Für die Kopfzeile der Maske.
    pub(crate) fn anzeige(&self) -> Option<&'static str> {
        (self.angelegt && self.gesichert.is_some() && self.ungesichert_seit.is_none())
            .then_some("Entwurf gespeichert")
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
                    cx.subscribe_in(feld, window, |dies, _, ereignis, window, cx| {
                        if let InputEvent::Change = ereignis {
                            dies.entwurf_geaendert(window, cx);
                        }
                    })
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

/// Die Zeilen eines Ordners. Im Ordner „Entwürfe" eine je Entwurf statt je
/// Gespräch, samt denen, die nur auf diesem Gerät liegen.
pub(crate) async fn zeilen_lesen(
    kern: &Kern,
    ordner_id: String,
    entwuerfe: bool,
) -> mail_core::Ergebnis<Vec<ThreadZeile>> {
    if entwuerfe {
        return kern.entwuerfe(ordner_id).await;
    }
    kern.threads(ordner_id, None, 100)
        .await
        .map(|seite| seite.zeilen)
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
        let seit = *maske
            .entwurf
            .ungesichert_seit
            .get_or_insert_with(Instant::now);
        let warten = PAUSE.min(SPAETESTENS.saturating_sub(seit.elapsed()));
        let uhr = cx.background_executor().timer(warten);
        maske.entwurf._pause = Some(cx.spawn_in(window, async move |dies, cx| {
            uhr.await;
            dies.update_in(cx, |dies, window, cx| dies.entwurf_sichern(window, cx))
                .ok();
        }));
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
        maske.entwurf.ungesichert_seit = None;
        let inhalt = maske.inhalt(cx);
        if maske.entwurf.gesichert.as_ref() == Some(&inhalt) {
            cx.notify();
            return;
        }
        // Bilder im Text liegen beim Entwurf, nicht im Dokument.
        let bilder = maske.text.update(cx, |feld, _| feld.neue_bilder_nehmen());
        let zurueck = bilder.clone();
        let feld = maske.text.clone();
        maske.entwurf.stand += 1;
        maske.entwurf.gesichert = Some(inhalt.clone());
        let (id, stand) = (maske.entwurf.id.clone(), maske.entwurf.stand);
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
                match ergebnis {
                    Ok(anhaenge) => {
                        maske.entwurf.angelegt = true;
                        if maske.entwurf.anhangstand == anhangstand {
                            maske.anhaenge = anhaenge;
                        }
                        dies.entwurf_bald_zum_server(window, cx);
                        if dies.entwuerfe_gewaehlt() {
                            dies.liste_nachladen(window, cx);
                        }
                    }
                    Err(fehler) => {
                        tracing::error!(%fehler, "Entwurf nicht gesichert");
                        maske.entwurf.gesichert = None;
                        dies.hinweis =
                            Some(format!("Der Entwurf ließ sich nicht sichern: {fehler}"));
                    }
                }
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
        match gesichert {
            Ok(anhaenge) => {
                maske.entwurf.gesichert = Some(inhalt);
                maske.entwurf.angelegt = true;
                maske.anhaenge = anhaenge;
                true
            }
            Err(fehler) => {
                tracing::error!(%fehler, "Entwurf nicht gesichert");
                maske.entwurf.gesichert = None;
                self.hinweis = Some(format!("Der Entwurf ließ sich nicht sichern: {fehler}"));
                cx.notify();
                false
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
        Entwurfsinhalt, Entwurfsstand, Instant, Schreibart, ohne_eigenen_text, vorbelegung,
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
        assert_eq!(stand.anzeige(), Some("Entwurf gespeichert"));
        // Weitergetippt: weg, bis die nächste Sicherung beginnt.
        stand.ungesichert_seit = Some(Instant::now());
        assert_eq!(stand.anzeige(), None);
        stand.ungesichert_seit = None;
        assert_eq!(stand.anzeige(), Some("Entwurf gespeichert"));
        // Fehler beim Sichern: nicht behaupten, es sei gesichert.
        stand.gesichert = None;
        assert_eq!(stand.anzeige(), None);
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
