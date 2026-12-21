//! Ein Mailserver im Speicher. Er überlebt den Dienst, wie ein echter.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use async_trait::async_trait;
use mail_abholer::eingang::{
    Eingangslesung, Eingangsmail, Eingangspost, Eingangsrunde, Eingangsstelle,
};
use mail_abholer::entwurf::Antwortablage;
use mail_abholer::postfach::Postfach as Eingangspostfach;
use mail_abholer::uebergabestand::{Erbe, Uebergabestand, Unklare, anwenden};
use mail_core::Antwortauftrag;
use mail_proto::pruefsumme;
use rustymail_kanal::postfach::{Ergebnis, Postfach, Postfachfehler};

pub const KONTO: &str = "konto-1";
pub const ADRESSE: &str = "wir@example.org";
pub const MARKE: &str = "meine-marke";

#[derive(Default)]
pub struct Zustand {
    mails: Vec<Vec<u8>>,
    /// Diese Mail (nach ihrer Nummer) gibt der Server nicht heraus.
    pub unlesbar: Option<usize>,
    /// So groß nennt er jede Mail, statt nachzumessen.
    pub angebliche_groesse: Option<u32>,
    pub gelesen: usize,
    /// Beim nächsten Lesen verstummt der Server, ohne aufzulegen.
    pub verstummt: bool,
    pub marke: Option<String>,
    /// So oft wurde nach der Marke gefragt.
    pub gefragt: usize,
    /// Nach so vielen weiteren Fragen gehört die Marke einem anderen Gerät.
    pub wechselt_nach: Option<(usize, String)>,
    /// Je Marke der hinterlegte Übergabestand.
    pub staende: HashMap<String, Uebergabestand>,
    pub geschriebene_staende: usize,
    /// Der Server lehnt es ab, einen Stand zu speichern.
    pub ohne_staende: bool,
    /// Solange gesetzt, scheitert alles daran.
    pub fehler: Option<Postfachfehler>,
    /// Alles, was je abgelegt wurde.
    pub abgelegt: Vec<Antwortauftrag>,
    /// Was davon noch in „Entwürfe“ liegt.
    pub entwuerfe: Vec<String>,
    pub beim_ablegen: Option<Ergebnis<Antwortablage>>,
}

pub struct Testpostfach(Mutex<Zustand>);

impl Testpostfach {
    pub fn neu() -> Self {
        Self(Mutex::new(Zustand {
            marke: Some(MARKE.into()),
            ..Zustand::default()
        }))
    }

    pub fn zustand(&self) -> MutexGuard<'_, Zustand> {
        self.0.lock().unwrap()
    }

    /// Legt eine Mail in den Eingang und nennt die Id, die sie bei nanohive
    /// haben muss.
    pub fn mail(&self, betreff: &str, text: &str) -> String {
        let roh = format!(
            "From: Erika Muster <erika@example.org>\r\nSubject: {betreff}\r\n\
             Message-ID: <{betreff}@example.org>\r\nReferences: <davor@example.org>\r\n\
             Date: Fri, 18 Dec 2026 22:04:00 +0100\r\n\r\n{text}"
        );
        self.roh(roh.into_bytes())
    }

    /// Dasselbe mit einer fertigen Mail.
    pub fn roh(&self, roh: Vec<u8>) -> String {
        let id = pruefsumme(&roh);
        self.zustand().mails.push(roh);
        id
    }

    /// Scheitert, solange der Server gestört ist.
    fn da(&self) -> Ergebnis<MutexGuard<'_, Zustand>> {
        let zustand = self.zustand();
        match &zustand.fehler {
            Some(fehler) => Err(fehler.clone()),
            None => Ok(zustand),
        }
    }
}

fn nummer(mail: &Eingangsmail) -> usize {
    mail.kennung.parse().unwrap()
}

#[async_trait]
impl Eingangspostfach for Testpostfach {
    async fn marke_gilt(&self, _konto_id: &str, marke: Option<&str>) -> Ergebnis<bool> {
        let mut zustand = self.da()?;
        zustand.gefragt += 1;
        if let Some((noch, neue)) = zustand.wechselt_nach.take() {
            if noch == 0 {
                zustand.marke = Some(neue);
            } else {
                zustand.wechselt_nach = Some((noch - 1, neue));
            }
        }
        Ok(zustand.marke.as_deref() == marke)
    }

    async fn stand_hinterlegen(
        &self,
        _konto_id: &str,
        marke: &str,
        stand: &Uebergabestand,
    ) -> Ergebnis<()> {
        let mut zustand = self.da()?;
        if zustand.ohne_staende {
            return Err(Postfachfehler::GehtNicht("METADATA abgelehnt".into()));
        }
        zustand.geschriebene_staende += 1;
        zustand.staende.insert(marke.into(), stand.clone());
        Ok(())
    }

    async fn stand_abgeben(
        &self,
        konto_id: &str,
        marke: &str,
        stand: Option<&Uebergabestand>,
    ) -> Ergebnis<()> {
        let abgeschaltet = self.da()?.marke.is_none();
        match stand {
            _ if abgeschaltet => self.stand_loeschen(konto_id, marke).await,
            Some(stand) => self.stand_hinterlegen(konto_id, marke, stand).await,
            None => Ok(()),
        }
    }

    async fn stand_loeschen(&self, _konto_id: &str, marke: &str) -> Ergebnis<()> {
        self.da()?.staende.remove(marke);
        Ok(())
    }

    async fn erben(
        &self,
        _konto_id: &str,
        vorgaenger: &[String],
        stelle: &mut Eingangsstelle,
    ) -> Ergebnis<Erbe> {
        let zustand = self.da()?;
        let stand = vorgaenger.iter().find_map(|m| zustand.staende.get(m));
        let vorher = stelle.offen.len();
        let Some(unklare) = stand.and_then(|stand| anwenden(stand, stelle)) else {
            return Ok(Erbe::KeinStand);
        };
        Ok(Erbe::Stand {
            offen: stelle.offen.len() - vorher,
            unklare: unklare
                .into_iter()
                .map(|mail| Unklare {
                    mail,
                    betreff: None,
                })
                .collect(),
        })
    }

    async fn neue(&self, _konto_id: &str, stelle: &mut Eingangsstelle) -> Ergebnis<Eingangsrunde> {
        let zustand = self.da()?;
        let ab: usize = stelle.marke.as_deref().map_or(0, |m| m.parse().unwrap());
        let anzahl = zustand.mails.len();
        stelle.offen.extend((ab..anzahl).map(|nummer| Eingangsmail {
            kennung: nummer.to_string(),
            merkmal: format!("m{nummer}"),
        }));
        stelle.marke = Some(anzahl.to_string());
        stelle.bestand = Some(1);
        Ok(Eingangsrunde {
            neue: anzahl - ab,
            neu_nummeriert: false,
        })
    }

    async fn groesse(
        &self,
        _konto_id: &str,
        _stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Option<u32>> {
        let zustand = self.da()?;
        let echte = zustand.mails[nummer(mail)].len() as u32;
        Ok(Some(zustand.angebliche_groesse.unwrap_or(echte)))
    }

    async fn lesen(
        &self,
        _konto_id: &str,
        _stelle: &Eingangsstelle,
        mail: &Eingangsmail,
    ) -> Ergebnis<Eingangslesung> {
        if std::mem::take(&mut self.da()?.verstummt) {
            std::future::pending::<()>().await;
        }
        let mut zustand = self.da()?;
        zustand.gelesen += 1;
        if zustand.unlesbar == Some(nummer(mail)) {
            return Err(Postfachfehler::GehtNicht("NO".into()));
        }
        let roh = zustand.mails[nummer(mail)].clone();
        Ok(Eingangslesung::Post(Eingangspost {
            id: pruefsumme(&roh),
            roh,
        }))
    }

}

#[async_trait]
impl Postfach for Testpostfach {
    async fn konten(&self) -> Ergebnis<Vec<(String, String)>> {
        Ok(vec![(KONTO.into(), ADRESSE.into())])
    }

    async fn pruefen(&self, _konto_id: &str) -> Ergebnis<()> {
        self.da().map(|_| ())
    }

    async fn antwort_ablegen(&self, auftrag: Antwortauftrag) -> Ergebnis<Antwortablage> {
        let mut zustand = self.da()?;
        if let Some(ausgang) = zustand.beim_ablegen.clone() {
            return ausgang;
        }
        zustand.entwuerfe.push(auftrag.aktion_id.clone());
        zustand.abgelegt.push(auftrag);
        Ok(Antwortablage::Abgelegt)
    }

    async fn antwort_liegt(&self, _konto_id: &str, aktion_id: &str) -> Ergebnis<bool> {
        Ok(self.da()?.entwuerfe.iter().any(|id| id == aktion_id))
    }
}
