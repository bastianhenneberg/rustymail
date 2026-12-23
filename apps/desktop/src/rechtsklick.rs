//! Das Kontextmenü an einem Gespräch der Liste (Rechtsklick, Umschalt+F10).
//!
//! **Wofür es gilt.** Für das angeklickte Gespräch — nicht für das, das
//! gerade offen ist. Gehört das angeklickte zur Auswahl, gilt es für die
//! ganze Auswahl (wie in Thunderbird und Outlook). Dieselbe Regel nimmt das
//! Ziehen (`gezogen_fuer`): Was man greift, ist, was man bewegt.
//!
//! **Was es anbietet.** Nur, was das Konto kann. Archiv, Spam und Papierkorb
//! werden nach derselben Regel gesucht wie beim Wegräumen im Kern
//! (`mail_core::ordner_fuer_rolle`): Fehlt der Ordner, ist der Eintrag aus.
//! Antworten und Weiterleiten gibt es nur für ein einzelnes Gespräch.
//!
//! Tastenkürzel stehen keine daneben: Für diese Aktionen gibt es (noch)
//! keine.

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use mail_core::{OrdnerAnsicht, Ordnerrolle, Schreibart};

use crate::{Postfach, Symbol};

/// Die Gespräche, auf die eine Aktion wirkt — alle aus einem Ordner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ziel {
    pub ordner_id: String,
    pub thread_ids: Vec<String>,
}

impl Ziel {
    pub(crate) fn einzeln(ordner_id: String, thread_id: String) -> Self {
        Self {
            ordner_id,
            thread_ids: vec![thread_id],
        }
    }

    /// Ob das Gespräch `thread_id` aus `ordner_id` dazugehört.
    pub(crate) fn enthaelt(&self, ordner_id: &str, thread_id: &str) -> bool {
        self.ordner_id == ordner_id && self.thread_ids.iter().any(|id| id == thread_id)
    }
}

/// Worauf ein Rechtsklick (oder ein Griff zum Ziehen) wirkt: die Auswahl,
/// wenn das Angeklickte dazugehört, sonst nur das Angeklickte. Welches
/// Gespräch gerade offen ist, spielt keine Rolle.
///
/// `auswahl` in Listenreihenfolge, wie `auswahl_in_liste` sie liefert.
pub(crate) fn ziel_waehlen(geklickt: &str, auswahl: Vec<String>) -> Vec<String> {
    if auswahl.iter().any(|wahl| wahl == geklickt) {
        auswahl
    } else {
        vec![geklickt.to_owned()]
    }
}

/// Was das Menü über sein Ziel wissen muss, gelesen beim Öffnen.
/// Also read by the selection bar (`multi_select.rs`).
#[derive(Debug, Default)]
pub(crate) struct Stand {
    /// Eines der Gespräche ist ungelesen → „Als gelesen markieren".
    pub(crate) ungelesen: bool,
    /// Alle sind markiert → „Markierung entfernen".
    pub(crate) markiert: bool,
    pub(crate) archiv: Option<String>,
    /// Kennung und Anzeigename — der Name steht in der Quittung.
    pub(crate) spam: Option<(String, String)>,
    pub(crate) papierkorb: Option<String>,
    /// Wohin „Verschieben nach" führen kann: (Kennung, Anzeigename).
    pub(crate) ablageorte: Vec<(String, String)>,
}

/// Der Ordner zur Rolle — außer es ist der, aus dem das Ziel kommt.
fn anderswo(ordner: &[OrdnerAnsicht], rolle: Ordnerrolle, von: &str) -> Option<String> {
    mail_core::ordner_fuer_rolle(ordner, rolle)
        .map(|gefunden| gefunden.id.clone())
        .filter(|id| id != von)
}

/// Die Ordner eines Kontos, in die ein Gespräch aus `von` verschoben werden
/// kann: derselbe Konto, nicht `von` selbst und nicht „Schlummern" (dorthin
/// gehört eine Zeit).
fn ablageorte(ordner: &[OrdnerAnsicht], von: &str) -> Vec<(String, String)> {
    ordner
        .iter()
        .filter(|ordner| ordner.rolle != Ordnerrolle::Schlummern)
        .filter(|ordner| crate::ziehen::darf_ablegen(von, &ordner.id))
        .map(|ordner| (ordner.id.clone(), crate::ordner_anzeigename(ordner)))
        .collect()
}

impl Postfach {
    /// Das Ziel eines Rechtsklicks auf die Zeile `stelle` der Liste.
    pub(crate) fn ziel_zeile(&self, stelle: usize) -> Option<Ziel> {
        let ordner_id = self.gewaehlter_ordner.clone()?;
        let zeile = self.threads.get(stelle)?;
        Some(Ziel {
            ordner_id,
            thread_ids: ziel_waehlen(&zeile.thread_id, self.auswahl_in_liste()),
        })
    }

    /// Das offene Gespräch — für die Werkzeugleiste darüber.
    pub(crate) fn ziel_offen(&self) -> Option<Ziel> {
        let (_, ordner_id, thread_id) = self.gespraech_bezug()?;
        Some(Ziel::einzeln(ordner_id, thread_id))
    }

    /// Ist das offene Gespräch Teil des Ziels?
    pub(crate) fn offen_im_ziel(&self, ziel: &Ziel) -> bool {
        self.gespraech_bezug()
            .is_some_and(|(_, ordner, thread)| ziel.enthaelt(&ordner, &thread))
    }

    pub(crate) fn menuestand(&self, ziel: &Ziel) -> Stand {
        let in_liste = self.gewaehlter_ordner.as_deref() == Some(ziel.ordner_id.as_str());
        let zeilen: Vec<_> = self
            .threads
            .iter()
            .filter(|_| in_liste)
            .chain(
                self.suchergebnis
                    .iter()
                    .flat_map(|ergebnis| &ergebnis.treffer)
                    .filter(|treffer| treffer.ordner_id == ziel.ordner_id)
                    .map(|treffer| &treffer.zeile),
            )
            .filter(|zeile| ziel.thread_ids.contains(&zeile.thread_id))
            .collect();
        // Die Ordner des gewählten Kontos — ein Ziel aus einem anderen
        // findet hier nichts, dann bleiben die Einträge aus.
        let ordner: &[OrdnerAnsicht] = if ziel_im_konto(&self.ordner, &ziel.ordner_id) {
            &self.ordner
        } else {
            &[]
        };
        Stand {
            ungelesen: zeilen.iter().any(|zeile| zeile.ungelesen),
            markiert: !zeilen.is_empty() && zeilen.iter().all(|zeile| zeile.markiert),
            archiv: anderswo(ordner, Ordnerrolle::Archiv, &ziel.ordner_id),
            spam: anderswo(ordner, Ordnerrolle::Spam, &ziel.ordner_id).and_then(|id| {
                let name = ordner
                    .iter()
                    .find(|ordner| ordner.id == id)
                    .map(crate::ordner_anzeigename)?;
                Some((id, name))
            }),
            papierkorb: anderswo(ordner, Ordnerrolle::Papierkorb, &ziel.ordner_id),
            ablageorte: ablageorte(ordner, &ziel.ordner_id),
        }
    }

    /// Antworten oder Weiterleiten auf ein Gespräch, das nicht offen sein
    /// muss. Ist es offen, gilt dieselbe Nachricht wie in der Leiste; sonst
    /// die jüngste.
    pub(crate) fn antworten_auf(
        &mut self,
        art: Schreibart,
        ziel: Ziel,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let [thread_id] = ziel.thread_ids.as_slice() else {
            return;
        };
        if self.offen_im_ziel(&ziel) {
            let bezug = crate::antwortziel(&self.nachrichten, &self.aufgeklappt)
                .map(|nachricht| nachricht.id.clone());
            self.schreiben_oeffnen(art, bezug, None, window, cx);
            return;
        }
        let Some(kern) = self.kern.clone() else {
            return;
        };
        let (ordner_id, thread_id) = (ziel.ordner_id.clone(), thread_id.clone());
        self.im_kern(
            window,
            cx,
            async move { kern.gespraech(ordner_id, thread_id).await },
            move |dies, ergebnis, window, cx| match ergebnis {
                Ok(nachrichten) => {
                    let bezug = nachrichten.last().map(|nachricht| nachricht.id.clone());
                    dies.schreiben_oeffnen(art, bezug, None, window, cx);
                }
                Err(fehler) => {
                    dies.hinweis = Some(fehler.to_string());
                    cx.notify();
                }
            },
        );
    }

    /// Das Menü für `ziel`. Der Zustand (gelesen, markiert, Ordner) wird
    /// beim Öffnen gelesen, nicht beim Zeichnen der Zeile.
    pub(crate) fn kontextmenue(
        postfach: WeakEntity<Postfach>,
        ziel: Ziel,
    ) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        move |menue, window, cx| {
            let Some(stand) = postfach
                .upgrade()
                .map(|dies| dies.read(cx).menuestand(&ziel))
            else {
                return menue;
            };
            menue_bauen(menue, postfach.clone(), ziel.clone(), stand, window, cx)
        }
    }
}

/// Ob `ordner_id` zum Konto gehört, dessen Ordner `ordner` sind.
fn ziel_im_konto(ordner: &[OrdnerAnsicht], ordner_id: &str) -> bool {
    ordner.first().is_some_and(|erster| {
        crate::ziehen::darf_ablegen(&erster.id, ordner_id) || erster.id == ordner_id
    })
}

/// Ein Eintrag, der auf `postfach` etwas tut.
fn eintrag(
    beschriftung: impl Into<SharedString>,
    symbol: Symbol,
    postfach: &WeakEntity<Postfach>,
    tun: impl Fn(&mut Postfach, &mut Window, &mut Context<Postfach>) + 'static,
) -> PopupMenuItem {
    let postfach = postfach.clone();
    PopupMenuItem::new(beschriftung)
        .icon(symbol)
        .on_click(move |_, window, cx| {
            postfach.update(cx, |dies, cx| tun(dies, window, cx)).ok();
        })
}

/// One entry per folder `ziel` can be moved to — for the context menu and
/// the selection bar.
pub(crate) fn move_entries(
    mut menue: PopupMenu,
    postfach: &WeakEntity<Postfach>,
    ziel: &Ziel,
    orte: &[(String, String)],
) -> PopupMenu {
    for (id, name) in orte {
        let (ziel, id, name) = (ziel.clone(), id.clone(), name.clone());
        menue = menue.item(eintrag(
            name.clone(),
            Symbol::Folder,
            postfach,
            move |dies, window, cx| {
                dies.ablegen(ziel.clone(), id.clone(), name.clone(), window, cx)
            },
        ));
    }
    menue.scrollable(true).max_h(px(420.0))
}

fn menue_bauen(
    menue: PopupMenu,
    postfach: WeakEntity<Postfach>,
    ziel: Ziel,
    stand: Stand,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let einzeln = ziel.thread_ids.len() == 1;
    let antwort = |beschriftung: &'static str, symbol: Symbol, art: Schreibart| {
        let ziel = ziel.clone();
        eintrag(beschriftung, symbol, &postfach, move |dies, window, cx| {
            dies.antworten_auf(art, ziel.clone(), window, cx)
        })
        .disabled(!einzeln)
    };
    let menue = menue
        .min_w(px(220.0))
        .item(antwort("Antworten", Symbol::Reply, Schreibart::Antworten))
        .item(antwort(
            "Allen antworten",
            Symbol::ReplyAll,
            Schreibart::AllenAntworten,
        ))
        .item(antwort(
            "Weiterleiten",
            Symbol::Forward,
            Schreibart::Weiterleiten,
        ))
        .separator();

    let gelesen = stand.ungelesen;
    let markiert = !stand.markiert;
    let menue = menue
        .item({
            let ziel = ziel.clone();
            eintrag(
                if gelesen {
                    "Als gelesen markieren"
                } else {
                    "Als ungelesen markieren"
                },
                if gelesen {
                    Symbol::MailOpen
                } else {
                    Symbol::Mail
                },
                &postfach,
                move |dies, window, cx| dies.gelesen_setzen(gelesen, ziel.clone(), window, cx),
            )
        })
        .item({
            let ziel = ziel.clone();
            eintrag(
                if markiert {
                    "Markieren"
                } else {
                    "Markierung entfernen"
                },
                if markiert {
                    Symbol::Star
                } else {
                    Symbol::StarFill
                },
                &postfach,
                move |dies, window, cx| dies.markieren(markiert, ziel.clone(), window, cx),
            )
        });
    let schlummern = {
        let (postfach, ziel) = (postfach.clone(), ziel.clone());
        move |menue, _window: &mut Window, _cx: &mut Context<PopupMenu>| {
            crate::ziehen::schlummer_eintraege(menue, postfach.clone(), Some(ziel.clone()))
        }
    };
    let menue = menue
        .submenu_with_icon(
            Some(Symbol::AlarmClock.into()),
            "Schlummern",
            window,
            cx,
            schlummern,
        )
        .separator();

    let wegraeumen = |beschriftung: &'static str, symbol: Symbol, rolle: Ordnerrolle, da: bool| {
        let ziel = ziel.clone();
        eintrag(beschriftung, symbol, &postfach, move |dies, window, cx| {
            dies.wegraeumen(rolle.clone(), ziel.clone(), window, cx)
        })
        .disabled(!da)
    };
    let menue = menue.item(wegraeumen(
        "Archivieren",
        Symbol::Archive,
        Ordnerrolle::Archiv,
        stand.archiv.is_some(),
    ));

    let menue = if stand.ablageorte.is_empty() {
        menue.item(
            PopupMenuItem::new("Verschieben nach")
                .icon(Symbol::Folder)
                .disabled(true),
        )
    } else {
        let (postfach, ziel, orte) = (postfach.clone(), ziel.clone(), stand.ablageorte.clone());
        menue.submenu_with_icon(
            Some(Symbol::Folder.into()),
            "Verschieben nach",
            window,
            cx,
            move |menue, _window, _cx| move_entries(menue, &postfach, &ziel, &orte),
        )
    };

    let menue = menue.item({
        let ziel = ziel.clone();
        let spam = stand.spam.clone();
        eintrag(
            "Als Spam verschieben",
            Symbol::OctagonAlert,
            &postfach,
            move |dies, window, cx| {
                if let Some((nach, name)) = spam.clone() {
                    dies.ablegen(ziel.clone(), nach, name, window, cx)
                }
            },
        )
        .disabled(stand.spam.is_none())
    });

    menue.item(
        wegraeumen(
            "Löschen",
            Symbol::Trash,
            Ordnerrolle::Papierkorb,
            stand.papierkorb.is_some(),
        )
        .when(stand.papierkorb.is_some(), PopupMenuItem::danger),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    // Siehe `main.rs`: `gpui_kit::*` überdeckt sonst `#[test]`.
    use core::prelude::v1::test;

    fn ids(namen: &[&str]) -> Vec<String> {
        namen.iter().map(|name| (*name).to_owned()).collect()
    }

    /// Ohne Auswahl wirkt der Rechtsklick nur auf das Angeklickte.
    #[test]
    fn ohne_auswahl_nur_das_angeklickte() {
        assert_eq!(ziel_waehlen("b", Vec::new()), ids(&["b"]));
    }

    /// Gehört das Angeklickte zur Auswahl, gilt die ganze Auswahl.
    #[test]
    fn angeklickt_in_der_auswahl_nimmt_die_auswahl() {
        assert_eq!(
            ziel_waehlen("b", ids(&["a", "b", "c"])),
            ids(&["a", "b", "c"])
        );
    }

    /// Außerhalb der Auswahl angeklickt: nur dieses — die Auswahl wird
    /// nicht mitgerissen.
    #[test]
    fn angeklickt_ausserhalb_der_auswahl_nur_das_angeklickte() {
        assert_eq!(ziel_waehlen("d", ids(&["a", "b"])), ids(&["d"]));
    }

    /// Das geöffnete Gespräch ist nicht das Ziel, wenn ein anderes
    /// angeklickt wurde.
    #[test]
    fn das_geoeffnete_ist_nicht_das_ziel() {
        let ziel = Ziel {
            ordner_id: "k/INBOX".into(),
            thread_ids: ziel_waehlen("angeklickt", Vec::new()),
        };
        assert!(!ziel.enthaelt("k/INBOX", "offen"));
        assert!(ziel.enthaelt("k/INBOX", "angeklickt"));
        // Derselbe Thread in einem anderen Ordner ist ein anderes Gespräch.
        assert!(!ziel.enthaelt("k/Archive", "angeklickt"));
    }

    fn ordner(id: &str, rolle: Ordnerrolle) -> OrdnerAnsicht {
        let pfad = id.split_once('/').map_or(id, |(_, pfad)| pfad);
        OrdnerAnsicht {
            id: id.into(),
            pfad: pfad.into(),
            beschriftung: pfad.into(),
            rolle,
            gesamt: 0,
            ungelesen: 0,
            serverrolle: None,
            parent_id: None,
        }
    }

    /// Gmail hat kein Archiv, nur „Alle Nachrichten" (`\All`). Die Leiste
    /// archiviert dorthin, also ist „Archivieren" im Menü auch an — nur
    /// nicht in „Alle Nachrichten" selbst.
    #[test]
    fn archiv_bei_gmail_ueber_alle_nachrichten() {
        let gmail = [
            ordner("g/INBOX", Ordnerrolle::Eingang),
            OrdnerAnsicht {
                serverrolle: Some("all".into()),
                ..ordner("g/[Gmail]/All Mail", Ordnerrolle::Sonstiger)
            },
        ];
        assert_eq!(
            anderswo(&gmail, Ordnerrolle::Archiv, "g/INBOX").as_deref(),
            Some("g/[Gmail]/All Mail")
        );
        assert_eq!(
            anderswo(&gmail, Ordnerrolle::Archiv, "g/[Gmail]/All Mail"),
            None
        );
    }

    /// Kein Archiv-Ordner → Archivieren aus; im Archiv selbst auch.
    #[test]
    fn archiv_nur_wenn_das_konto_eins_hat() {
        let ohne = [ordner("k/INBOX", Ordnerrolle::Eingang)];
        assert_eq!(anderswo(&ohne, Ordnerrolle::Archiv, "k/INBOX"), None);
        let mit = [
            ordner("k/INBOX", Ordnerrolle::Eingang),
            ordner("k/Archive", Ordnerrolle::Sonstiger),
        ];
        assert_eq!(
            anderswo(&mit, Ordnerrolle::Archiv, "k/INBOX").as_deref(),
            Some("k/Archive")
        );
        assert_eq!(anderswo(&mit, Ordnerrolle::Archiv, "k/Archive"), None);
    }

    /// „Verschieben nach" bietet weder den eigenen Ordner noch „Schlummern"
    /// noch Ordner eines anderen Kontos an.
    #[test]
    fn ablageorte_ohne_eigenen_und_schlummern() {
        let liste = [
            ordner("k/INBOX", Ordnerrolle::Eingang),
            ordner("k/Projekte", Ordnerrolle::Sonstiger),
            ordner("k/Schlummern", Ordnerrolle::Schlummern),
            ordner("j/INBOX", Ordnerrolle::Eingang),
        ];
        let orte: Vec<_> = ablageorte(&liste, "k/INBOX")
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(orte, ids(&["k/Projekte"]));
    }
}
