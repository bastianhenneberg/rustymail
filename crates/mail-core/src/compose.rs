//! Schreiben: Antworten, Allen antworten, Weiterleiten, neue Mail.
//!
//! Zwei Hälften. Die **Vorlage** belegt eine Maske vor — wer ist Empfänger,
//! wie heisst der Betreff, was wird zitiert. Der **Bau** macht aus dem, was
//! die Person daraus gemacht hat, eine fertige RFC-5322-Nachricht.
//!
//! Beides steht im Kern und nicht in der Oberfläche, weil es drei
//! Oberflächen gibt. „Allen antworten" ohne die eigene Adresse, ein „Re:"
//! ohne „Re: AW:", eine Blindkopie, die nicht im Kopf der versandten Mail
//! steht: Das soll einmal richtig sein, nicht dreimal fast.
//!
//! Was eine Antwort zu einer Antwort macht, ist nicht das „Re:" im Betreff,
//! sondern `In-Reply-To` und `References`. Fehlen die, landet sie beim
//! Empfänger als neues Gespräch — auch wenn der Betreff stimmt. Das fällt
//! dem Absender nie auf, weil sein eigener Client über den Betreff
//! zusammenführt.

use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address as HeaderAddress;
pub(crate) use mail_fetcher::draft::signature_block;
use mail_parser::MessageParser;
use mail_sync::threading;

use crate::body;
use crate::error::{CoreError, Result};
use crate::info::{Address, AttachmentInfo};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum ComposeKind {
    New,
    Reply,
    ReplyAll,
    Forward,
}

/// Womit die Maske vorbelegt wird.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ComposeTemplate {
    pub account_id: String,
    pub kind: ComposeKind,
    /// Unter dieser Kennung speichert die Maske ihren Entwurf
    /// (`Kern::entwurf_speichern`). Es gibt ihn erst, wenn sie das tut.
    pub draft_id: String,
    /// Die Signatur des Kontos samt Trenner („-- "), fertig zum Einsetzen:
    /// unter den eigenen Text, bei Antworten über das Zitat. Nur bei einer
    /// Klartext-Signatur; bei einer HTML-Signatur `None`.
    pub signature: Option<String>,
    /// Das Konto hat eine HTML-Signatur. Sie steht NICHT im Text: Die Maske
    /// zeigt sie als Vorschau unter dem Text (`Kern::signatur`) und gibt mit
    /// `Entwurfsinhalt::mit_signatur` an, ob sie mitgeht.
    pub html_signature: bool,
    /// Das Konto schreibt neue Mails formatiert (`Kern::schreibweise_setzen`).
    /// Bei „Nur Text“ steht eine HTML-Signatur als ihre Textfassung in
    /// `signatur`, und `html_signatur` ist falsch — die Mail geht als reiner
    /// Text.
    pub formatted: bool,
    /// Die Nachricht, auf die sich die Mail bezieht. Geht unverändert in den
    /// Sendeauftrag zurück.
    pub reference_local_id: Option<String>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    pub quote: Option<Quote>,
    /// Was beim Weiterleiten mitgeht. Bei Antworten leer: Wer antwortet,
    /// schickt dem Absender nicht seine eigenen Anhänge zurück.
    pub attachments: Vec<AttachmentInfo>,
}

/// Die Nachricht, auf die sich die neue bezieht.
///
/// Die Einleitungszeile („Am 13.12.2026 schrieb …") baut die Oberfläche:
/// Ein Datum formatiert jede Plattform mit ihren eigenen, lokalisierten
/// Mitteln. Deshalb kommen hier die Teile, nicht der fertige Satz.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Quote {
    pub from: Address,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    pub sent_at: i64,
    /// Beim Antworten Zeile für Zeile mit „> " eingerückt, beim
    /// Weiterleiten unverändert.
    pub text: String,
    /// Das Original als Dokument zum formatierten Zitieren: aus seinem HTML
    /// (bereinigt), sonst aus seinem Text. Nicht eingerückt — das tut
    /// `schreibdokument::zitat_dokument`. Bilder des Originals sind nicht
    /// dabei (sie stehen dort als ihr Alt-Text); Tabellen bleiben bewahrt.
    pub document: crate::compose_document::ComposeDocument,
}

/// Was die Person abschickt.
///
/// Die Empfänger kommen als Text, so wie sie im Feld stehen: Zerlegt wird
/// hier, damit „Name <a@b>, c@d; e@f" auf allen Plattformen dasselbe ergibt.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct OutgoingMail {
    pub account_id: String,
    pub kind: ComposeKind,
    pub reference_local_id: Option<String>,
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// Eigene Dateien, die mitgehen — zusätzlich zu dem, was beim
    /// Weiterleiten ohnehin mitgeht.
    pub files: Vec<DraftFile>,
}

/// Eine Datei, die die Person anhängt.
///
/// Sie kommt als Bytes über die Grenze, nicht als Pfad: iOS und Android
/// geben einer App keinen frei lesbaren Pfad, sondern einen Inhalt, den sie
/// selbst lesen muss. Den Medientyp darf die Oberfläche mitgeben, wenn ihr
/// System ihn kennt; sonst rät ihn der Kern aus der Endung.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DraftFile {
    pub file_name: String,
    pub media_type: Option<String>,
    pub content: Vec<u8>,
}

/// Wie viel an Anhängen eine Mail höchstens mitnimmt: 25 MiB, gezählt als
/// Rohbytes aller Anhänge zusammen.
///
/// 25 MB ist die Grenze, die Gmail und Outlook nennen und die die meisten
/// anderen übernommen haben. Mit der Base64-Kodierung wird die Mail rund ein
/// Drittel größer; die Server zählen meist die kodierte Mail und lassen
/// dafür Luft (Gmail nimmt rund 35 MB an). Wer an einen kleineren Server
/// schickt, bekommt die Ablehnung vom Server — aber niemand wartet
/// minutenlang auf den Versand einer Mail, die keiner annimmt.
pub const MAX_ATTACHMENTS: u64 = 25 * 1024 * 1024;

/// Was aus der Rohfassung einer Nachricht zum Schreiben gebraucht wird.
pub(crate) struct Header {
    pub from: Option<Address>,
    pub reply_to: Vec<Address>,
    pub to: Vec<Address>,
    pub cc: Vec<Address>,
    pub subject: String,
    pub sent_at: i64,
    pub message_id: Option<String>,
    pub references: Vec<String>,
    pub text: String,
    /// Der HTML-Teil, bereinigt — zum formatierten Zitieren.
    pub html: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
}

pub(crate) fn read_header(raw_data: &[u8], local_id: &str) -> Option<Header> {
    let message = MessageParser::default().parse(raw_data)?;
    let parsed = body::parse(raw_data, local_id)?;

    // Zum Zitieren ist der Textteil besser als der aus dem HTML gewonnene
    // Text: Er ist das, was der Absender als Text gemeint hat.
    let html = parsed.html.clone();
    let text = match parsed.text {
        Some(text) => text,
        None => match body::as_body(None, parsed.html) {
            crate::info::Body::Text { content } => content,
            crate::info::Body::Html { text_fallback, .. } => text_fallback,
        },
    };

    Some(Header {
        from: body::addresses(message.from()).into_iter().next(),
        reply_to: body::addresses(message.reply_to()),
        to: parsed.to,
        cc: parsed.cc,
        subject: message.subject().unwrap_or_default().to_owned(),
        sent_at: message
            .date()
            .map(|time| time.to_timestamp() * 1000)
            .unwrap_or(0),
        message_id: message.message_id().map(str::to_owned),
        references: message
            .references()
            .map(|list| list.iter().map(str::to_owned).collect())
            .unwrap_or_default(),
        text,
        html,
        attachments: parsed
            .attachments
            .into_iter()
            .filter(|attachment| !attachment.inline)
            .collect(),
    })
}

/// Absender, An und Kopie aus der Rohfassung — nur die Kopfzeilen, ohne
/// den Körper zu zerlegen. Für die Leseansicht, die das je Nachricht braucht.
pub(crate) fn participants(
    raw_data: &[u8],
) -> Option<(Option<Address>, Vec<Address>, Vec<Address>)> {
    let message = MessageParser::default().parse_headers(raw_data)?;
    Some((
        body::addresses(message.from()).into_iter().next(),
        body::addresses(message.to()),
        body::addresses(message.cc()),
    ))
}

/// Belegt die Maske vor.
pub(crate) fn template(
    kind: ComposeKind,
    account_id: &str,
    own_address: &str,
    reference: Option<(&str, &Header)>,
) -> ComposeTemplate {
    let empty = ComposeTemplate {
        account_id: account_id.to_owned(),
        kind,
        draft_id: uuid::Uuid::new_v4().to_string(),
        // Setzt der Kern ein, der das Konto kennt.
        signature: None,
        html_signature: false,
        formatted: true,
        reference_local_id: None,
        to: Vec::new(),
        cc: Vec::new(),
        subject: String::new(),
        quote: None,
        attachments: Vec::new(),
    };
    let Some((local_id, header)) = reference else {
        return empty;
    };
    if kind == ComposeKind::New {
        return empty;
    }

    let from = header.from.clone().unwrap_or(Address {
        name: None,
        address: String::new(),
    });
    // Auf die eigene Nachricht antworten heisst: an deren Empfänger, nicht
    // an sich selbst. So antwortet man aus „Gesendet" heraus nach.
    let written_by_self = addresses_equal(&from.address, own_address);

    let mut to: Vec<Address> = Vec::new();
    let mut cc: Vec<Address> = Vec::new();
    match kind {
        ComposeKind::Reply | ComposeKind::ReplyAll => {
            if written_by_self {
                to = header.to.clone();
            } else if !header.reply_to.is_empty() {
                to = header.reply_to.clone();
            } else if !from.address.is_empty() {
                to = vec![from.clone()];
            }
            if kind == ComposeKind::ReplyAll {
                let more = if written_by_self {
                    header.cc.clone()
                } else {
                    header.to.iter().chain(header.cc.iter()).cloned().collect()
                };
                cc = more;
            }
        }
        ComposeKind::Forward | ComposeKind::New => {}
    }
    // Die eigene Adresse fliegt raus, und niemand steht zweimal da — auch
    // nicht einmal in An und einmal in Kopie.
    // Eine Mail an sich selbst: Dann bleibt man eben drin, statt eine
    // Antwort ohne Empfänger vorzubelegen.
    let before = to.clone();
    to.retain(|address| !addresses_equal(&address.address, own_address));
    if to.is_empty() {
        to = before;
    }
    to = without_duplicates(to, &[]);
    cc.retain(|address| !addresses_equal(&address.address, own_address));
    cc = without_duplicates(cc, &to);

    let subject = match kind {
        ComposeKind::Forward => with_prefix(&header.subject, "Fwd:", is_forward),
        _ => with_prefix(&header.subject, "Re:", threading::is_reply),
    };

    let text = match kind {
        ComposeKind::Forward => header.text.trim_end().to_owned(),
        _ => indent(&header.text),
    };
    let document = quotable(header);

    ComposeTemplate {
        reference_local_id: Some(local_id.to_owned()),
        to,
        cc,
        subject,
        quote: Some(Quote {
            from,
            to: header.to.clone(),
            cc: header.cc.clone(),
            subject: header.subject.clone(),
            sent_at: header.sent_at,
            text,
            document,
        }),
        attachments: if kind == ComposeKind::Forward {
            header.attachments.clone()
        } else {
            Vec::new()
        },
        ..empty
    }
}

/// Das Original als Dokument. Bilder des Originals gehen nicht mit (ihre
/// Teile gehören zur anderen Mail); an ihrer Stelle steht ihr Alt-Text.
fn quotable(header: &Header) -> crate::compose_document::ComposeDocument {
    use crate::compose_document::{ComposeDocument, Run};
    let mut document = match header
        .html
        .as_deref()
        .filter(|html| !html.trim().is_empty())
    {
        Some(html) => crate::compose_document::from_html(html),
        None => ComposeDocument::from_text(&header.text),
    };
    for block in &mut document.blocks {
        for run in &mut block.runs {
            if let Some(image) = run.image.take() {
                let old = image.old.trim();
                *run = Run {
                    text: if old.is_empty() {
                        String::new()
                    } else {
                        format!("[{old}]")
                    },
                    ..run.clone()
                };
            }
        }
    }
    document.normalize();
    document
}

fn addresses_equal(links: &str, right: &str) -> bool {
    links.trim().eq_ignore_ascii_case(right.trim())
}

fn without_duplicates(list: Vec<Address>, already_there: &[Address]) -> Vec<Address> {
    let mut result: Vec<Address> = Vec::with_capacity(list.len());
    for address in list {
        let duplicate = result
            .iter()
            .chain(already_there.iter())
            .any(|existing| addresses_equal(&existing.address, &address.address));
        if !duplicate && !address.address.trim().is_empty() {
            result.push(address);
        }
    }
    result
}

pub(crate) fn with_prefix(
    subject: &str,
    prefix: &str,
    already_has: impl Fn(&str) -> bool,
) -> String {
    if subject.trim().is_empty() {
        return prefix.to_owned();
    }
    if already_has(subject) {
        subject.to_owned()
    } else {
        format!("{prefix} {subject}")
    }
}

/// „Fwd:", „Fw:" und das deutsche „WG:" zählen. Wer nur auf „Fwd:" prüft,
/// baut „Fwd: WG: Angebot".
fn is_forward(subject: &str) -> bool {
    let lower = subject.trim_start().to_lowercase();
    ["fwd:", "fw:", "wg:"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn indent(text: &str) -> String {
    text.trim_end()
        .lines()
        .map(|row| {
            if row.is_empty() {
                ">".to_owned()
            } else {
                format!("> {row}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Zerlegt ein Empfängerfeld: „Name <a@b>, c@d; "Nachname, Vorname" <e@f>".
///
/// Ein Komma in Anführungszeichen oder spitzen Klammern trennt nicht. Was
/// keine Adresse ist, wird gemeldet und nicht still übergangen — sonst geht
/// eine Mail an zwei von drei Leuten, und niemand merkt es.
pub fn read_addresses(field: &str) -> Result<Vec<Address>> {
    split_addresses(field)
        .iter()
        .map(|piece| {
            read_address(piece).ok_or_else(|| CoreError::InvalidInput {
                reason: format!("„{piece}“ ist keine E-Mail-Adresse."),
            })
        })
        .collect()
}

/// Wie `adressen_lesen`, für einen Entwurf: Was noch keine Adresse ist, wird
/// übergangen. Der Entwurf auf diesem Gerät behält das Feld, wie es ist; nur
/// seine Kopie beim Server muss mit gültigen Kopfzeilen auskommen.
pub(crate) fn valid_addresses(field: &str) -> Vec<Address> {
    split_addresses(field)
        .iter()
        .filter_map(|piece| read_address(piece))
        .collect()
}

/// Adressen so, wie man sie in ein Feld tippen würde — das Gegenstück zu
/// `adressen_lesen`.
pub fn addresses_as_field(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(|address| match &address.name {
            Some(name) if !name.trim().is_empty() && name != &address.address => {
                // Diese Zeichen im Namen brächen das Feld an der falschen
                // Stelle auf. Ein Anführungszeichen darin geht verloren.
                let name = name.replace('"', "");
                if name.contains([',', ';', '<', '>']) {
                    format!("\"{name}\" <{}>", address.address)
                } else {
                    format!("{name} <{}>", address.address)
                }
            }
            _ => address.address.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn split_addresses(field: &str) -> Vec<String> {
    let mut pieces = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut in_brackets = false;
    for chars in field.chars() {
        match chars {
            '"' => in_quotes = !in_quotes,
            '<' if !in_quotes => in_brackets = true,
            '>' if !in_quotes => in_brackets = false,
            ',' | ';' | '\n' if !in_quotes && !in_brackets => {
                pieces.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(chars);
    }
    pieces.push(current);
    pieces
        .iter()
        .map(|piece| piece.trim().to_owned())
        .filter(|piece| !piece.is_empty())
        .collect()
}

fn read_address(piece: &str) -> Option<Address> {
    let (name, address) = match (piece.rfind('<'), piece.ends_with('>')) {
        (Some(start), true) => {
            let name = piece[..start].trim().trim_matches('"').trim();
            let address = piece[start + 1..piece.len() - 1].trim();
            ((!name.is_empty()).then(|| name.to_owned()), address)
        }
        _ => (None, piece),
    };
    is_address(address).then(|| Address {
        name,
        address: address.to_owned(),
    })
}

fn is_address(text: &str) -> bool {
    // Kein Punkt in der Domain verlangt: `postmaster@localhost` und Namen im
    // eigenen Netz sind gültig, und das eigene Testkonto heisst so.
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@')
        && !text
            .chars()
            .any(|chars| chars.is_whitespace() || matches!(chars, '<' | '>' | ',' | ';' | '"'))
}

/// Ein Anhang, der mitgeht — beim Weiterleiten aus der Rohfassung, sonst
/// aus den Dateien, die die Person angehängt hat.
pub(crate) struct Attachment {
    pub file_name: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

/// Die eigenen Dateien als Beilagen. Der Dateiname wird bereinigt — er geht
/// in den Kopf der Mail, und ein „../" oder ein Zeilenumbruch hat dort
/// nichts zu suchen.
pub(crate) fn attachments_from_files(files: Vec<DraftFile>) -> Vec<Attachment> {
    files
        .into_iter()
        .map(|file| {
            let file_name = crate::attachment::safe_file_name(&file.file_name);
            let media_type = file
                .media_type
                .map(|main_type| main_type.trim().to_owned())
                .filter(|main_type| main_type.contains('/') && !main_type.contains(['\r', '\n']))
                .unwrap_or_else(|| guess_media_type(&file_name).to_owned());
            Attachment {
                file_name,
                media_type,
                content: file.content,
            }
        })
        .collect()
}

/// Der Medientyp aus der Endung. Eine kleine Tabelle der Typen, die man
/// tatsächlich anhängt; alles andere ist `application/octet-stream`. Damit
/// kann jeder Empfänger umgehen — er bietet die Datei zum Speichern an,
/// statt sie falsch zu öffnen.
pub fn guess_media_type(file_name: &str) -> &'static str {
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "pdf" => "application/pdf",
        "txt" | "log" => "text/plain",
        "csv" => "text/csv",
        "md" => "text/markdown",
        "htm" | "html" => "text/html",
        "ics" => "text/calendar",
        "vcf" => "text/vcard",
        "xml" => "application/xml",
        "json" => "application/json",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "heic" => "image/heic",
        "tif" | "tiff" => "image/tiff",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "zip" => "application/zip",
        "gz" => "application/gzip",
        "7z" => "application/x-7z-compressed",
        "eml" => "message/rfc822",
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        _ => "application/octet-stream",
    }
}

/// Prüft, ob die Anhänge zusammen unter der Grenze bleiben. Vor dem Senden,
/// damit eine zu große Mail gar nicht erst ins Netz geht.
pub(crate) fn check_size(attachments: &[Attachment]) -> Result<()> {
    let total: u64 = attachments.iter().map(|b| b.content.len() as u64).sum();
    if total <= MAX_ATTACHMENTS {
        return Ok(());
    }
    let mb = |bytes: u64| format!("{:.1}", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",");
    Err(CoreError::InvalidInput {
        reason: format!(
            "Die Anhänge sind zusammen {} MB groß. Mehr als {} MB nehmen viele \
             Mailserver nicht an — bitte eine Datei weglassen oder als Link schicken.",
            mb(total),
            MAX_ATTACHMENTS / (1024 * 1024)
        ),
    })
}

/// Die echten Anhänge einer Nachricht, ohne Inline-Bilder: Die gehören zur
/// Signatur oder zum Layout des Originals und nicht in die Weiterleitung.
pub(crate) fn attachments(raw_data: &[u8]) -> Vec<Attachment> {
    attachments_if(raw_data, |part| {
        !(part.is_inline() || part.content_id().is_some())
    })
}

fn attachments_if(
    raw_data: &[u8],
    pick: impl Fn(&mail_parser::MessagePart<'_>) -> bool,
) -> Vec<Attachment> {
    let Some(message) = MessageParser::default().parse(raw_data) else {
        return Vec::new();
    };
    message
        .attachments()
        .enumerate()
        .filter(|(_, part)| pick(part))
        .map(|(position, part)| Attachment {
            file_name: part
                .attachment_name()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("Anhang-{}", position + 1)),
            media_type: part
                .content_type()
                .map(|main_type| match main_type.subtype() {
                    Some(subtype) => format!("{}/{}", main_type.ctype(), subtype),
                    None => main_type.ctype().to_owned(),
                })
                .unwrap_or_else(|| "application/octet-stream".to_owned()),
            content: part.decoded().into_owned(),
        })
        .collect()
}

/// Alles, was in die fertige Nachricht geht.
pub(crate) struct Outcome<'a> {
    pub from_name: Option<&'a str>,
    pub from_address: &'a str,
    pub to: &'a [Address],
    pub cc: &'a [Address],
    pub bcc: &'a [Address],
    pub subject: &'a str,
    pub text: &'a str,
    /// Die Message-Id der Nachricht, auf die geantwortet wird.
    pub reference: Option<&'a str>,
    /// Die bisherige Kette. Die Kennung des Bezugs kommt ans Ende.
    pub references: &'a [String],
    pub attachments: &'a [Attachment],
    pub sent_at: i64,
    /// Die HTML-Signatur, die eingesetzt wird. Mit ihr wird die Mail
    /// `multipart/alternative` mit einem HTML-Teil, ihre Bilder gehen als
    /// `multipart/related`.
    pub signature: Option<&'a crate::signature::SignaturePart>,
    /// Formatiert geschrieben: Dann gilt das Dokument und nicht `text`, und
    /// die Mail hat immer einen HTML-Teil.
    pub document: Option<&'a crate::compose_document::ComposeDocument>,
    /// Die Bilder im Text des Dokuments. Mit geht nur, worauf es zeigt.
    pub images: &'a [crate::compose_document::ComposeImage],
}

/// Baut die fertige Nachricht und gibt sie samt Message-Id zurück.
///
/// `mit_blindkopie`: Nur für die Kopie in „Gesendet". In der versandten
/// Fassung darf die Blindkopie nicht im Kopf stehen — sonst ist sie keine.
/// Die Empfänger der Blindkopie bekommen die Mail über den Umschlag, nicht
/// über den Kopf.
pub(crate) fn build(outgoing: &Outcome<'_>, with_bcc: bool) -> (Vec<u8>, String) {
    let own_id = format!(
        "{}.{}@rustymail",
        outgoing.sent_at,
        // Kein Zufall: Dieselbe Eingabe muss dieselbe Nachricht ergeben,
        // sonst lässt sich ein Sendevorgang nicht wiederholen, ohne eine
        // zweite Mail zu erzeugen — und die Kopie in „Gesendet" bekäme eine
        // andere Kennung als die versandte Mail.
        outgoing.from_address.replace(['@', '.'], "-")
    );
    let raw = build_with_id(outgoing, with_bcc, &own_id);
    (raw, own_id)
}

/// Wie `bauen`, mit vorgegebener Message-Id (ohne spitze Klammern). Für die
/// Kopie eines Entwurfs, die darüber wiedergefunden wird.
pub(crate) fn build_with_id(outgoing: &Outcome<'_>, with_bcc: bool, own_id: &str) -> Vec<u8> {
    let mut chain: Vec<String> = outgoing
        .references
        .iter()
        .map(|entry| threading::clean_id(entry))
        .collect();
    if let Some(reference) = outgoing.reference {
        let clean_name = threading::clean_id(reference);
        if !chain.contains(&clean_name) {
            chain.push(clean_name);
        }
    }

    // Ohne Namen nur die Adresse — nicht `"post@x.de" <post@x.de>`.
    let from = match outgoing
        .from_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
    {
        Some(name) => {
            HeaderAddress::new_address(Some(name.to_owned()), outgoing.from_address.to_owned())
        }
        None => HeaderAddress::new_address(None::<String>, outgoing.from_address.to_owned()),
    };
    let mut builder = MessageBuilder::new()
        .from(from)
        .subject(outgoing.subject)
        .message_id(own_id.to_owned())
        .date(outgoing.sent_at / 1000);
    builder = match (outgoing.document, outgoing.signature) {
        (Some(document), signature) => builder.body(body_formatted(outgoing, document, signature)),
        (None, None) => builder.text_body(outgoing.text),
        (None, Some(signature)) => builder.body(body_with_signature(outgoing, signature)),
    };

    if !outgoing.to.is_empty() {
        builder = builder.to(list(outgoing.to));
    }
    if !outgoing.cc.is_empty() {
        builder = builder.cc(list(outgoing.cc));
    }
    if with_bcc && !outgoing.bcc.is_empty() {
        builder = builder.bcc(list(outgoing.bcc));
    }
    if let Some(reference) = outgoing.reference {
        builder = builder.in_reply_to(threading::clean_id(reference));
    }
    if !chain.is_empty() {
        builder = builder.references(chain);
    }
    if outgoing.signature.is_none() && outgoing.document.is_none() {
        for attachment in outgoing.attachments {
            builder = builder.attachment(
                attachment.media_type.clone(),
                attachment.file_name.clone(),
                attachment.content.as_slice(),
            );
        }
    }

    builder.write_to_vec().unwrap_or_default()
}

/// Der Körper einer Mail mit HTML-Signatur. Von Hand gebaut, weil
/// mail-builder Inline-Bilder neben die Anhänge in `multipart/mixed` legt;
/// dort gehören sie nicht hin, und manche Programme zeigen sie dann als
/// Anhang statt im Text.
///
/// ```text
/// multipart/mixed              (nur mit Anhängen)
/// ├─ multipart/alternative
/// │  ├─ text/plain             Text + „-- " + Textfassung der Signatur + Zitat
/// │  └─ multipart/related      (nur mit Bildern)
/// │     ├─ text/html           Text + Signatur + Zitat
/// │     └─ image/…             Content-ID, inline — je Bild
/// └─ Anhänge
/// ```
fn body_with_signature<'a>(
    outgoing: &'a Outcome<'_>,
    signature: &'a crate::signature::SignaturePart,
) -> mail_builder::mime::MimePart<'a> {
    use mail_builder::mime::MimePart;

    let text = MimePart::new(
        "text/plain",
        std::borrow::Cow::<str>::Owned(crate::signature::text_with_signature(
            outgoing.text,
            signature,
        )),
    );
    let html = MimePart::new(
        "text/html",
        std::borrow::Cow::<str>::Owned(crate::signature::html_with_signature(
            outgoing.text,
            signature,
        )),
    );
    let html = if signature.images.is_empty() {
        html
    } else {
        let mut parts = vec![html];
        for image in &signature.images {
            parts.push(
                MimePart::new(image.media_type.as_str(), image.content.as_slice())
                    .inline()
                    .cid(image.content_id.clone()),
            );
        }
        MimePart::new("multipart/related", parts)
    };
    let alternative = MimePart::new("multipart/alternative", vec![text, html]);
    if outgoing.attachments.is_empty() {
        return alternative;
    }
    let mut parts = vec![alternative];
    for attachment in outgoing.attachments {
        parts.push(
            MimePart::new(
                attachment.media_type.as_str(),
                attachment.content.as_slice(),
            )
            .attachment(attachment.file_name.clone()),
        );
    }
    MimePart::new("multipart/mixed", parts)
}

/// Der Körper einer formatiert geschriebenen Mail.
///
/// ```text
/// multipart/mixed              (nur mit Anhängen)
/// ├─ multipart/alternative
/// │  ├─ text/plain             Textfassung des Dokuments (+ „-- " + Signatur)
/// │  └─ multipart/related      (nur mit Bildern)
/// │     ├─ text/html           Dokument, Signatur über dem Zitat
/// │     └─ image/…             Bilder im Text und der Signatur, je mit Content-ID
/// └─ Anhänge
/// ```
fn body_formatted<'a>(
    outgoing: &'a Outcome<'_>,
    document: &'a crate::compose_document::ComposeDocument,
    signature: Option<&'a crate::signature::SignaturePart>,
) -> mail_builder::mime::MimePart<'a> {
    use crate::compose_document::{ComposeDocument, blocks_as_html, html_frame};
    use mail_builder::mime::MimePart;

    let limit = document.quote_start();
    let (own, quote) = document.blocks.split_at(limit);
    let mut body = blocks_as_html(own);
    let mut text = ComposeDocument {
        blocks: own.to_vec(),
    }
    .as_text();
    if let Some(signature) = signature {
        body.push_str(&format!(
            "<div class=\"rustymail-signatur\" {}=\"1\">\n{}\n</div>\n",
            crate::signature::MARKER,
            crate::signature::narrow_images(&signature.html)
        ));
        text = text.trim_end().to_owned();
        text.push_str("\n\n-- \n");
        text.push_str(&signature.text_version);
    }
    if !quote.is_empty() {
        if signature.is_some() {
            body.push_str("<div><br></div>\n");
        }
        body.push_str(&blocks_as_html(quote));
        let quote_text = ComposeDocument {
            blocks: quote.to_vec(),
        }
        .as_text();
        text = text.trim_end().to_owned();
        text.push_str("\n\n");
        text.push_str(&quote_text);
    }
    text.push('\n');

    let used: std::collections::HashSet<&str> = document
        .images()
        .into_iter()
        .map(|image| image.content_id.as_str())
        .collect();
    let mut images: Vec<MimePart<'a>> = Vec::new();
    let mut existing: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for image in outgoing.images {
        if used.contains(image.content_id.as_str()) && existing.insert(image.content_id.as_str()) {
            images.push(
                MimePart::new(image.media_type.as_str(), image.content.as_slice())
                    .inline()
                    .cid(image.content_id.clone()),
            );
        }
    }
    for image in signature.map(|s| s.images.as_slice()).unwrap_or_default() {
        images.push(
            MimePart::new(image.media_type.as_str(), image.content.as_slice())
                .inline()
                .cid(image.content_id.clone()),
        );
    }

    let text = MimePart::new("text/plain", std::borrow::Cow::<str>::Owned(text));
    let html = MimePart::new(
        "text/html",
        std::borrow::Cow::<str>::Owned(html_frame(&body)),
    );
    let html = if images.is_empty() {
        html
    } else {
        let mut parts = vec![html];
        parts.extend(images);
        MimePart::new("multipart/related", parts)
    };
    let alternative = MimePart::new("multipart/alternative", vec![text, html]);
    if outgoing.attachments.is_empty() {
        return alternative;
    }
    let mut parts = vec![alternative];
    for attachment in outgoing.attachments {
        parts.push(
            MimePart::new(
                attachment.media_type.as_str(),
                attachment.content.as_slice(),
            )
            .attachment(attachment.file_name.clone()),
        );
    }
    MimePart::new("multipart/mixed", parts)
}

/// Die eingebetteten Bilder einer Nachricht, deren Content-ID in `cids`
/// steht — beim Wiederöffnen eines formatierten Entwurfs.
pub(crate) fn inline_images(
    raw_data: &[u8],
    cids: &std::collections::HashSet<String>,
) -> Vec<crate::compose_document::ComposeImage> {
    let Some(message) = MessageParser::default().parse(raw_data) else {
        return Vec::new();
    };
    message
        .attachments()
        .filter_map(|part| {
            let id = part
                .content_id()?
                .trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_owned();
            if !cids.contains(&id) {
                return None;
            }
            Some(crate::compose_document::ComposeImage {
                file_name: part
                    .attachment_name()
                    .map(str::to_owned)
                    .unwrap_or_else(|| "bild".to_owned()),
                media_type: part
                    .content_type()
                    .map(|main_type| match main_type.subtype() {
                        Some(subtype) => format!("{}/{}", main_type.ctype(), subtype),
                        None => main_type.ctype().to_owned(),
                    })
                    .unwrap_or_else(|| "application/octet-stream".to_owned()),
                content: part.decoded().into_owned(),
                content_id: id,
            })
        })
        .collect()
}

/// Alle Anhänge ausser den Bildern der eigenen Signatur und denen in `cids`.
pub(crate) fn attachments_except(
    raw_data: &[u8],
    cids: &std::collections::HashSet<String>,
) -> Vec<Attachment> {
    attachments_if(raw_data, |part| {
        !part.content_id().is_some_and(|id| {
            let id = id.trim().trim_start_matches('<').trim_end_matches('>');
            (id.starts_with(crate::signature::CID_PREFIX) && id.ends_with("@rustymail"))
                || cids.contains(id)
        })
    })
}

fn list(addresses: &[Address]) -> HeaderAddress<'_> {
    HeaderAddress::new_list(
        addresses
            .iter()
            .map(|address| {
                HeaderAddress::new_address(address.name.as_deref(), address.address.as_str())
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn addr(address: &str) -> Address {
        Address {
            name: None,
            address: address.to_owned(),
        }
    }

    fn header(from: &str, to: &[&str], cc: &[&str], subject: &str) -> Header {
        Header {
            from: Some(addr(from)),
            reply_to: Vec::new(),
            to: to.iter().map(|a| addr(a)).collect(),
            cc: cc.iter().map(|a| addr(a)).collect(),
            subject: subject.to_owned(),
            sent_at: 1_700_000_000_000,
            message_id: Some("<zweite@beispiel.de>".into()),
            html: None,
            references: vec!["<erste@beispiel.de>".into()],
            text: "Hallo\n\nGruss".into(),
            attachments: Vec::new(),
        }
    }

    fn addresses_of(list: &[Address]) -> Vec<&str> {
        list.iter().map(|a| a.address.as_str()).collect()
    }

    const ME: &str = "ich@beispiel.de";

    #[test]
    fn without_a_sender_name_only_the_address_is_in_from() {
        let empty: Vec<Address> = Vec::new();
        let to = vec![Address {
            name: None,
            address: "kunde@beispiel.de".into(),
        }];
        let outgoing = Outcome {
            from_name: None,
            from_address: "post@beispiel.de",
            to: &to,
            cc: &empty,
            bcc: &empty,
            subject: "Hallo",
            text: "Text",
            reference: None,
            references: &[],
            attachments: &[],
            sent_at: 1_797_000_000_000,
            signature: None,
            document: None,
            images: &[],
        };
        let (raw, _) = build(&outgoing, false);
        let text = String::from_utf8_lossy(&raw);
        let from = text
            .lines()
            .find(|row| row.starts_with("From:"))
            .expect("From");
        assert_eq!(from.trim(), "From: <post@beispiel.de>");
    }

    #[test]
    fn reply_goes_to_the_sender() {
        let k = header(
            "kunde@beispiel.de",
            &[ME, "kollege@beispiel.de"],
            &[],
            "Angebot",
        );
        let v = template(ComposeKind::Reply, "k", ME, Some(("n", &k)));
        assert_eq!(addresses_of(&v.to), ["kunde@beispiel.de"]);
        assert!(v.cc.is_empty());
        assert_eq!(v.subject, "Re: Angebot");
    }

    #[test]
    fn reply_to_takes_precedence_over_the_sender() {
        let mut k = header("newsletter@beispiel.de", &[ME], &[], "Neu");
        k.reply_to = vec![addr("antworten@beispiel.de")];
        let v = template(ComposeKind::Reply, "k", ME, Some(("n", &k)));
        assert_eq!(addresses_of(&v.to), ["antworten@beispiel.de"]);
    }

    #[test]
    fn reply_all_without_me_and_without_duplicates() {
        let k = header(
            "kunde@beispiel.de",
            &["ICH@Beispiel.de", "kollege@beispiel.de"],
            &[
                "kunde@beispiel.de",
                "chefin@beispiel.de",
                "kollege@beispiel.de",
            ],
            "Angebot",
        );
        let v = template(ComposeKind::ReplyAll, "k", ME, Some(("n", &k)));
        assert_eq!(addresses_of(&v.to), ["kunde@beispiel.de"]);
        assert_eq!(
            addresses_of(&v.cc),
            ["kollege@beispiel.de", "chefin@beispiel.de"]
        );
    }

    #[test]
    fn replying_to_own_mail_goes_to_its_recipients() {
        let k = header(
            ME,
            &["kunde@beispiel.de"],
            &["chefin@beispiel.de"],
            "Angebot",
        );
        let v = template(ComposeKind::ReplyAll, "k", ME, Some(("n", &k)));
        assert_eq!(addresses_of(&v.to), ["kunde@beispiel.de"]);
        assert_eq!(addresses_of(&v.cc), ["chefin@beispiel.de"]);
    }

    #[test]
    fn re_is_not_stacked_not_even_in_german() {
        let v = template(
            ComposeKind::Reply,
            "k",
            ME,
            Some(("n", &header("a@b.de", &[], &[], "AW: Angebot"))),
        );
        assert_eq!(v.subject, "AW: Angebot");
        let v = template(
            ComposeKind::Reply,
            "k",
            ME,
            Some(("n", &header("a@b.de", &[], &[], "Re: Angebot"))),
        );
        assert_eq!(v.subject, "Re: Angebot");
    }

    #[test]
    fn forward_has_no_recipient_and_a_fwd() {
        let v = template(
            ComposeKind::Forward,
            "k",
            ME,
            Some(("n", &header("a@b.de", &[ME], &[], "Angebot"))),
        );
        assert!(v.to.is_empty() && v.cc.is_empty());
        assert_eq!(v.subject, "Fwd: Angebot");
        let v = template(
            ComposeKind::Forward,
            "k",
            ME,
            Some(("n", &header("a@b.de", &[ME], &[], "WG: Angebot"))),
        );
        assert_eq!(v.subject, "WG: Angebot");
    }

    #[test]
    fn the_quote_is_indented_and_so_are_empty_lines() {
        let v = template(
            ComposeKind::Reply,
            "k",
            ME,
            Some(("n", &header("a@b.de", &[], &[], "x"))),
        );
        assert_eq!(v.quote.expect("zitat").text, "> Hallo\n>\n> Gruss");
    }

    #[test]
    fn addresses_with_names_commas_and_semicolons() {
        let list = read_addresses(
            "Kunde <kunde@beispiel.de>, \"Henneberg, Bastian\" <b@beispiel.de>; c@beispiel.de,",
        )
        .expect("lesbar");
        assert_eq!(
            addresses_of(&list),
            ["kunde@beispiel.de", "b@beispiel.de", "c@beispiel.de"]
        );
        assert_eq!(list[1].name.as_deref(), Some("Henneberg, Bastian"));
    }

    #[test]
    fn a_broken_address_is_reported_not_swallowed() {
        let error = read_addresses("a@beispiel.de, kollege").expect_err("muss scheitern");
        assert!(error.to_string().contains("kollege"), "{error}");
        assert!(read_addresses("@beispiel.de").is_err());
        assert!(read_addresses("a@").is_err());
        assert!(read_addresses("a b@beispiel.de").is_err());
        assert!(read_addresses("postmaster@localhost").is_ok());
        assert!(read_addresses("").expect("leer ist erlaubt").is_empty());
    }

    fn outgoing<'a>(
        to: &'a [Address],
        bcc: &'a [Address],
        reference: Option<&'a str>,
        chain: &'a [String],
    ) -> Outcome<'a> {
        Outcome {
            from_name: Some("Bastian"),
            from_address: ME,
            to,
            cc: &[],
            bcc,
            subject: "Re: Angebot",
            text: "Mache ich.",
            reference,
            references: chain,
            attachments: &[],
            sent_at: 1_700_000_000_000,
            signature: None,
            document: None,
            images: &[],
        }
    }

    fn as_text(raw_data: &[u8]) -> String {
        String::from_utf8_lossy(raw_data).to_string()
    }

    #[test]
    fn a_reply_carries_reference_and_chain() {
        let to = [addr("kunde@beispiel.de")];
        let chain = vec!["<erste@beispiel.de>".to_owned()];
        let (raw, _) = build(
            &outgoing(&to, &[], Some("<zweite@beispiel.de>"), &chain),
            false,
        );
        let text = as_text(&raw);
        assert!(text.contains("In-Reply-To: <zweite@beispiel.de>"), "{text}");
        let row = text
            .lines()
            .find(|z| z.starts_with("References:"))
            .unwrap_or_default();
        assert!(
            row.contains("erste@beispiel.de") && row.contains("zweite@beispiel.de"),
            "{text}"
        );
    }

    #[test]
    fn the_reference_is_not_twice_in_the_chain() {
        let to = [addr("kunde@beispiel.de")];
        let chain = vec!["<zweite@beispiel.de>".to_owned()];
        let (raw, _) = build(
            &outgoing(&to, &[], Some("zweite@beispiel.de"), &chain),
            false,
        );
        let text = as_text(&raw);
        let row = text
            .lines()
            .find(|z| z.starts_with("References:"))
            .unwrap_or_default();
        assert_eq!(row.matches("zweite@beispiel.de").count(), 1, "{row}");
    }

    #[test]
    fn the_bcc_is_only_in_the_saved_copy() {
        let to = [addr("kunde@beispiel.de")];
        let bcc = [addr("geheim@beispiel.de")];
        let (sending, id_sent) = build(&outgoing(&to, &bcc, None, &[]), false);
        let (sent_copy, id_filed) = build(&outgoing(&to, &bcc, None, &[]), true);
        assert!(!as_text(&sending).contains("geheim@beispiel.de"));
        assert!(as_text(&sent_copy).contains("geheim@beispiel.de"));
        // Dieselbe Mail — sonst passt die Kopie in „Gesendet" nicht zur
        // versandten, und der Verlauf zeigt sie zweimal.
        assert_eq!(id_sent, id_filed);
    }

    #[test]
    fn forwarded_attachments_come_out_again() {
        let to = [addr("kunde@beispiel.de")];
        let attachments = [Attachment {
            file_name: "zahlen.csv".into(),
            media_type: "text/csv".into(),
            content: b"a;b\n1;2\n".to_vec(),
        }];
        let mut a = outgoing(&to, &[], None, &[]);
        a.attachments = &attachments;
        let (raw, _) = build(&a, false);
        let again = attachments_from(&raw);
        assert_eq!(again, [("zahlen.csv".to_owned(), b"a;b\n1;2\n".to_vec())]);
    }

    fn attachments_from(raw: &[u8]) -> Vec<(String, Vec<u8>)> {
        attachments(raw)
            .into_iter()
            .map(|b| (b.file_name, b.content))
            .collect()
    }

    fn file(name: &str, main_type: Option<&str>, content: Vec<u8>) -> DraftFile {
        DraftFile {
            file_name: name.to_owned(),
            media_type: main_type.map(str::to_owned),
            content,
        }
    }

    #[test]
    fn an_own_file_comes_out_byte_for_byte() {
        let to = [addr("kunde@beispiel.de")];
        // Jeder Bytewert einmal, dazu CR und LF mitten drin: Was die
        // Kodierung verbiegt, fällt hier auf.
        let content: Vec<u8> = (0..=255u8).chain(*b"\r\n\r\n.\r\n").collect();
        let own = attachments_from_files(vec![file("Bericht.pdf", None, content.clone())]);
        let mut a = outgoing(&to, &[], None, &[]);
        a.attachments = &own;
        let (raw, _) = build(&a, false);

        let again = attachments(&raw);
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].file_name, "Bericht.pdf");
        assert_eq!(again[0].media_type, "application/pdf");
        assert_eq!(again[0].content, content);
    }

    #[test]
    fn the_ui_media_type_wins_else_the_extension() {
        let attachments = attachments_from_files(vec![
            file("bild.PNG", None, vec![1]),
            file("notiz", Some("text/plain"), vec![2]),
            file("unbekannt.xyz", None, vec![3]),
            // Ein Zeilenumbruch im Typ wäre eine eingeschmuggelte Kopfzeile.
            file("a.csv", Some("text/plain\r\nBcc: x@y.de"), vec![4]),
            file("../../.bashrc", None, vec![5]),
        ]);
        let types: Vec<&str> = attachments.iter().map(|b| b.media_type.as_str()).collect();
        assert_eq!(
            types,
            [
                "image/png",
                "text/plain",
                "application/octet-stream",
                "text/csv",
                "application/octet-stream"
            ]
        );
        assert_eq!(attachments[4].file_name, "bashrc");
    }

    #[test]
    fn the_limit_counts_all_attachments_together() {
        let mib = 1024 * 1024;
        let exact =
            attachments_from_files(vec![file("a.bin", None, vec![0; MAX_ATTACHMENTS as usize])]);
        assert!(check_size(&exact).is_ok(), "genau 25 MiB passen noch");

        // Einzeln jede unter der Grenze, zusammen darüber.
        let mut attachments = attachments_from_files(vec![file("a.bin", None, vec![0; 20 * mib])]);
        attachments.extend(attachments_from_files(vec![file(
            "b.bin",
            None,
            vec![0; 6 * mib],
        )]));
        let error = check_size(&attachments).expect_err("26 MiB sind zu viel");
        assert!(matches!(error, CoreError::InvalidInput { .. }), "{error:?}");
        let text = error.to_string();
        assert!(text.contains("26,0 MB") && text.contains("25 MB"), "{text}");
    }

    #[test]
    fn forwarded_and_own_attachments_go_along_together() {
        // Die weitergeleitete Mail, wie sie im Postfach liegt.
        let to = [addr("kunde@beispiel.de")];
        let original = [Attachment {
            file_name: "zahlen.csv".into(),
            media_type: "text/csv".into(),
            content: b"a;b\n1;2\n".to_vec(),
        }];
        let mut a = outgoing(&to, &[], None, &[]);
        a.attachments = &original;
        let (raw_original, _) = build(&a, false);

        // So setzt `Kern::senden` die Beilagen zusammen.
        let mut new_attachments = attachments(&raw_original);
        new_attachments.extend(attachments_from_files(vec![file(
            "foto.jpg",
            None,
            vec![0xFF, 0xD8, 0xFF, 0x00, 0x42],
        )]));
        check_size(&new_attachments).expect("klein genug");
        let mut a = outgoing(&to, &[], None, &[]);
        a.attachments = &new_attachments;
        let (raw, _) = build(&a, true);

        let again: Vec<(String, String, Vec<u8>)> = attachments(&raw)
            .into_iter()
            .map(|b| (b.file_name, b.media_type, b.content))
            .collect();
        assert_eq!(
            again,
            [
                (
                    "zahlen.csv".into(),
                    "text/csv".into(),
                    b"a;b\n1;2\n".to_vec()
                ),
                (
                    "foto.jpg".into(),
                    "image/jpeg".into(),
                    vec![0xFF, 0xD8, 0xFF, 0x00, 0x42]
                ),
            ]
        );
    }

    #[test]
    fn the_header_reads_what_the_template_needs() {
        let to = [addr("kunde@beispiel.de")];
        let chain = vec!["<erste@beispiel.de>".to_owned()];
        let (raw, id) = build(
            &outgoing(&to, &[], Some("<zweite@beispiel.de>"), &chain),
            false,
        );
        let k = read_header(&raw, "n").expect("lesbar");
        assert_eq!(k.from.expect("von").address, ME);
        assert_eq!(addresses_of(&k.to), ["kunde@beispiel.de"]);
        assert_eq!(k.message_id.as_deref(), Some(id.as_str()));
        assert_eq!(k.references, ["erste@beispiel.de", "zweite@beispiel.de"]);
        assert_eq!(k.text.trim(), "Mache ich.");
        assert_eq!(k.sent_at, 1_700_000_000_000);
    }
}
