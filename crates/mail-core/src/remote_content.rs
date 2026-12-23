//! Externe Bilder eines Absenders ohne Nachfrage laden (#11657).
//!
//! Der Abruf eines externen Bildes verrät dem Absender, dass und wann gelesen
//! wurde. Wer das für einen Absender in Kauf nimmt, soll es einmal sagen
//! müssen und nicht bei jeder Mail.
//!
//! **Eine Absenderadresse ist leicht gefälscht.** Ohne Prüfung lüde die
//! Freigabe für `shop@beispiel.de` auch die Zählpixel von jedem, der diese
//! Adresse ins „Von" schreibt. Deshalb entscheidet der Kern je Nachricht, was
//! gilt — die Oberfläche fragt nur:
//!
//! | `Authentication-Results` des Empfangsservers    | Freigegebener Absender |
//! |--------------------------------------------------|------------------------|
//! | `dkim=pass` oder `dmarc=pass` für seine Domain   | lädt sofort            |
//! | da, aber nichts davon (`fail`, `none`, fremd)    | bleibt aus, mit Hinweis |
//! | `dmarc=fail`, auch neben einem `pass`            | bleibt aus, mit Hinweis |
//! | fehlt ganz                                       | lädt sofort            |
//!
//! Der letzte Fall ist eine bewusste Lücke: Mancher Server prüft nicht oder
//! schreibt es nicht hin, und dort wäre die Freigabe sonst wirkungslos.
//!
//! Gelesen wird der Kopf aus der abgelegten Rohfassung. Sie liegt immer da,
//! wo es Bilder zu zeigen gibt — kein zusätzlicher Kopf beim Abgleich, und
//! Bestand braucht kein Nachtragen.
//!
//! Geladen wird über denselben Weg wie nach einem Klick (`Kern::fremdes_bild`).

use mail_parser::{HeaderName, MessageParser};

use crate::body;
use crate::core::{Core, store_error};
use crate::error::{CoreError, Result};

/// Was für die externen Bilder einer Nachricht gilt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum RemoteContentPermission {
    /// Der Absender ist nicht freigegeben: fragen.
    NotAllowed,
    /// Freigegeben: ohne Nachfrage laden.
    Allowed,
    /// Freigegeben, aber ob die Mail wirklich von ihm kommt, hat der
    /// Empfangsserver nicht bestätigt. Bilder bleiben aus; die Oberfläche
    /// sagt, warum.
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct RemoteContentState {
    pub local_id: String,
    /// Die Adresse, für die eine Freigabe gälte, kleingeschrieben. Leer, wenn
    /// es keine eindeutige gibt — dann gibt es auch nichts freizugeben.
    pub sender: String,
    pub permission: RemoteContentPermission,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// Was für die externen Bilder dieser Nachrichten gilt, in derselben
    /// Reihenfolge. Nach jeder Änderung einer Freigabe neu fragen.
    pub async fn remote_content_state(
        &self,
        local_ids: Vec<String>,
    ) -> Result<Vec<RemoteContentState>> {
        let store = self.store()?;
        let allowed = store.remote_content().map_err(store_error)?;
        local_ids
            .into_iter()
            .map(|local_id| {
                let raw_data = store
                    .raw_message(&local_id)
                    .map_err(store_error)?
                    .and_then(|(_, raw_data)| raw_data)
                    .unwrap_or_default();
                let (sender, real) = check_sender(&raw_data).unwrap_or_default();
                Ok(RemoteContentState {
                    permission: match (allowed.contains(&sender), real) {
                        (false, _) => RemoteContentPermission::NotAllowed,
                        (true, true) => RemoteContentPermission::Allowed,
                        (true, false) => RemoteContentPermission::Unverified,
                    },
                    local_id,
                    sender,
                })
            })
            .collect()
    }

    /// Externe Bilder dieses Absenders künftig ohne Nachfrage laden.
    pub async fn set_remote_content(&self, sender: String) -> Result<()> {
        let sender = normalized_address(&sender);
        if !sender
            .split_once('@')
            .is_some_and(|(name, domain)| !name.is_empty() && !domain.is_empty())
        {
            return Err(CoreError::InvalidInput {
                reason: format!("„{sender}“ ist keine Absenderadresse."),
            });
        }
        self.store()?
            .set_remote_content(&sender)
            .map_err(store_error)
    }

    /// Wieder bei jeder Mail fragen.
    pub async fn remove_remote_content(&self, sender: String) -> Result<()> {
        self.store()?
            .remove_remote_content(&normalized_address(&sender))
            .map_err(store_error)
    }

    /// Alle freigegebenen Absender, nach dem Alphabet — für die Einstellungen.
    pub async fn remote_content_permissions(&self) -> Result<Vec<String>> {
        self.store()?.remote_content().map_err(store_error)
    }
}

/// So steht eine Adresse in der Freigabe: „Shop@Beispiel.DE“ und
/// „shop@beispiel.de“ sind derselbe Absender.
fn normalized_address(address: &str) -> String {
    address.trim().to_lowercase()
}

/// Der Absender einer Nachricht und ob die Freigabe für ihn gelten darf.
///
/// `None` ohne eindeutigen Absender. Zwei Adressen im „Von" sind erlaubt, aber
/// selten, und geprüft hat der Server nur eine davon: Dann gilt keine.
fn check_sender(raw_data: &[u8]) -> Option<(String, bool)> {
    let message = MessageParser::default().parse_headers(raw_data)?;
    let headers = message.headers();
    let mut from = headers
        .all(HeaderName::From)
        .flat_map(|header| body::addresses(header.value().as_address()));
    let (Some(sender), None) = (from.next(), from.next()) else {
        return None;
    };
    let sender = normalized_address(&sender.address);
    let (_, domain) = sender.rsplit_once('@')?;

    // Nur der OBERSTE zählt: Jeder Server setzt seinen Kopf über die, die
    // schon da sind. Was darunter steht, hat die Mail mitgebracht, und dort
    // kann jeder `dkim=pass` hineinschreiben. Deshalb auch nicht
    // `koepfe.get(…)` — das liefert den letzten.
    let real = headers
        .all(HeaderName::AuthenticationResults)
        .next()
        .is_none_or(|header| confirmed(&String::from_utf8_lossy(header.raw_value()), domain));
    Some((sender, real))
}

/// Ob ein `Authentication-Results` (RFC 8601) die Domain des „Von" bestätigt.
fn confirmed(header: &str, domain: &str) -> bool {
    let mut passed = false;
    for check in checks(header) {
        let info = |name: &str| {
            check
                .iter()
                .skip(1)
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        // Die erste Angabe ist Verfahren und Ergebnis. Der Name des Servers
        // davor ist keine Angabe und fällt weg; Microsoft lässt ihn aus.
        let Some((method, result)) = check.first() else {
            continue;
        };
        match (method.as_str(), result.as_str()) {
            // DMARC prüft immer die Domain des „Von". Steht sie dabei, muss
            // es auch diese sein.
            ("dmarc", "pass") => {
                passed |= info("header.from").is_none_or(|from| covers(from, domain));
            }
            ("dmarc", "fail") => return false,
            // Eine gültige Signatur sagt nur, WER unterschrieben hat. Ohne
            // den Vergleich käme jede Fälschung durch, die der Fälscher mit
            // seiner eigenen Domain signiert.
            ("dkim", "pass") => {
                passed |= info("header.d")
                    .or_else(|| info("header.i").and_then(|who| who.rsplit('@').next()))
                    .is_some_and(|who| covers(who, domain));
            }
            _ => {}
        }
    }
    passed
}

/// Ob `geprueft` für `domain` sprechen darf: dieselbe oder eine darüber.
/// Umgekehrt nicht — wem eine Unterdomain gehört, der ist nicht die Domain.
/// Die lockere Ausrichtung von DMARC kennt auch diese Richtung; sie meldet
/// dann der Server selbst mit `dmarc=pass`.
fn covers(checked: &str, domain: &str) -> bool {
    let checked = checked.trim_end_matches('.');
    checked == domain
        || (checked.contains('.')
            && domain
                .strip_suffix(checked)
                .is_some_and(|before| before.ends_with('.')))
}

/// Zerlegt den Kopf in seine Prüfungen, jede eine Folge von `name=wert`,
/// alles kleingeschrieben.
///
/// Kommentare und Anführungszeichen werden gelesen und nicht überlesen: In
/// beiden steht auch Text, den der Absender bestimmt (seine Umschlagadresse,
/// sein HELO), und darin darf ein `; dkim=pass` nichts bewirken.
fn checks(header: &str) -> Vec<Vec<(String, String)>> {
    let mut all = vec![vec![String::new()]];
    let mut chars = header.chars();
    let mut depth = 0_u32;
    let mut in_quotes = false;
    while let Some(one) = chars.next() {
        let words = all.last_mut().expect("nie leer");
        let word = words.last_mut().expect("nie leer");
        match one {
            '\\' if depth > 0 || in_quotes => {
                let next_item = chars.next();
                if depth == 0 {
                    word.extend(next_item);
                }
            }
            '"' if depth == 0 => in_quotes = !in_quotes,
            _ if in_quotes => word.push(one),
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            ';' => all.push(vec![String::new()]),
            _ if one.is_whitespace() => {
                if !word.is_empty() {
                    words.push(String::new());
                }
            }
            _ => word.push(one),
        }
    }

    all.into_iter()
        .map(|words| {
            // Um das Gleichheitszeichen darf Platz sein: „dkim = pass“.
            let mut details: Vec<String> = Vec::new();
            for word in words.into_iter().filter(|word| !word.is_empty()) {
                match details.last_mut() {
                    Some(before)
                        if (word.starts_with('=') && !before.contains('='))
                            || before.find('=') == Some(before.len() - 1) =>
                    {
                        before.push_str(&word);
                    }
                    _ => details.push(word),
                }
            }
            details
                .iter()
                .filter_map(|info| info.split_once('='))
                .map(|(name, value)| {
                    // „dkim/1=pass“: die Fassung des Verfahrens zählt nicht.
                    let name = name.split('/').next().unwrap_or_default();
                    (name.to_lowercase(), value.to_lowercase())
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests;
