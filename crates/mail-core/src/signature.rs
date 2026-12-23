//! HTML signatures with images, per account (#11448).
//!
//! Whoever has an HTML signature usually already has it as HTML — from Outlook,
//! from the web designer, from a generator. That is why there is no editor here,
//! but three ways in: paste HTML, insert an image, fetch remote images
//! once and embed them.
//!
//! **Sanitized on save**, with the same bar as when reading
//! (`body::sanitize`), and beyond that, whatever has no place in a signature
//! because it is inserted into other mails:
//! - `<style>` blocks: they would apply to the whole mail, not only to the
//!   signature, and Gmail partly throws them away anyway. What counts is in
//!   the `style` attributes — that is how generators build signatures.
//! - `url(…)` to remote servers (external CSS, background images).
//! - Comments, and so also Outlook's `<!--[if mso]>` switches.
//! - `<head>`, `<title>`, the frame of a whole document.
//!
//! **Images live with the account** (`signature_images`) and appear in the HTML only as
//! `cid:`. When sending they go along as `multipart/related` — remote images
//! are blocked by most recipients, embedded ones are not.

use std::collections::HashSet;

use mail_store::{SignatureImageRow, SignatureRow};

use crate::body;
use crate::compose::DraftFile;
use crate::core::{Core, store_error};
use crate::document::{self, Block};
use crate::error::{CoreError, Result};

/// A single image of the signature may be at most this large. A
/// signature goes along with every mail; a logo rarely needs more than 50 KB.
pub const SIGNATURE_IMAGE_MAX: usize = 1024 * 1024;

/// At most this many pixels wide or high. A logo for Retina screens
/// has 600–800; anything above that is a photo nobody has scaled down.
pub const SIGNATURE_IMAGE_PIXELS_MAX: u32 = 2000;

/// An image is shown at most this wide. Wider images (Retina logos)
/// get a width attribute, so that Outlook does not show them at full size.
const MAX_DISPLAY_WIDTH: u32 = 600;

/// No signature needs more HTML. Anything above that is a newsletter
/// or pasted Base64 that was too large.
const HTML_MAX: usize = 256 * 1024;

/// With this the core recognises its own signature in a mail again (reopening a
/// draft from the server). It sits on the element that wraps the signature.
pub(crate) const MARKER: &str = "data-rustymail-signatur";

/// The Content-IDs of signature images start like this. When a
/// draft is reopened they are not attachments.
pub(crate) const CID_PREFIX: &str = "signatur.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SignatureKind {
    /// Plain text, sits in the text of the mail with the delimiter "-- ".
    Text,
    /// HTML with embedded images. Not in the text, but inserted when
    /// the mail is built.
    Html,
}

/// An image of the HTML signature.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SignatureImage {
    /// Without angle brackets, as it appears in the HTML after `cid:`.
    pub content_id: String,
    pub file_name: String,
    pub media_type: String,
    pub content: Vec<u8>,
}

/// The signature of an account, as the settings show it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Signature {
    /// Which one applies.
    pub kind: SignatureKind,
    /// The plain-text signature, without delimiter. Is kept when switching
    /// to HTML.
    pub text: Option<String>,
    /// The HTML signature, sanitized; images as `cid:`.
    pub html: Option<String>,
    /// The images `html` points to. For the preview.
    pub images: Vec<SignatureImage>,
    /// This is how the HTML signature appears in the text part of the mail.
    pub text_version: String,
    /// Images that still come from a remote server.
    /// `Core::adopt_signature_images` embeds them.
    pub remote_images: u32,
    /// What happened at the last change that the person should know: what the
    /// sanitizing removed, which image did not arrive.
    pub hints: Vec<String>,
}

/// What is inserted when a mail is built.
#[derive(Debug, Clone)]
pub(crate) struct SignaturePart {
    pub html: String,
    pub text_version: String,
    pub images: Vec<SignatureImage>,
}

#[cfg_attr(feature = "ffi", uniffi::export(async_runtime = "tokio"))]
impl Core {
    /// The signature of an account — text, HTML and images.
    pub async fn signature(&self, account_id: String) -> Result<Signature> {
        self.read_signature(&account_id, Vec::new())
    }

    /// Switches which signature applies. The other one stays stored.
    pub async fn set_signature_kind(
        &self,
        account_id: String,
        kind: SignatureKind,
    ) -> Result<Signature> {
        let present = self
            .store()?
            .write_signature_kind(&account_id, kind_as_text(kind))
            .map_err(store_error)?;
        if !present {
            return Err(no_account(&account_id));
        }
        self.read_signature(&account_id, Vec::new())
    }

    /// Sets the HTML signature and switches the account to HTML.
    ///
    /// The HTML is sanitized. Embedded `data:` images (that is how
    /// generators and Outlook often insert them) become images of the signature;
    /// images that were already there and are still used stay. Remote
    /// images (`http…`) stay remote until `adopt_signature_images`.
    pub async fn set_html_signature(&self, account_id: String, html: String) -> Result<Signature> {
        if html.len() > HTML_MAX * 8 {
            // Rough check up front: Base64 images bloat what was pasted, so
            // check precisely only after extracting them.
            return Err(CoreError::InvalidInput {
                reason: "Das HTML ist zu groß für eine Signatur.".into(),
            });
        }
        let existing = self.read_signature_images(&account_id)?;
        let mut hints = Vec::new();
        let clean_name = sanitize_signature(&html, &mut hints);
        let (clean_name, new_ones) = extract_data_images(&clean_name, &mut hints);
        let known: HashSet<String> = existing
            .iter()
            .chain(new_ones.iter())
            .map(|image| image.content_id.clone())
            .collect();
        let (clean_name, _) = remove_unusable_sources(&clean_name, &known, &mut hints);
        if clean_name.len() > HTML_MAX {
            return Err(CoreError::InvalidInput {
                reason: format!(
                    "Das HTML ist nach dem Bereinigen {} KB groß. Mehr als {} KB braucht \
                     keine Signatur.",
                    clean_name.len() / 1024,
                    HTML_MAX / 1024
                ),
            });
        }
        let images = existing.into_iter().chain(new_ones).collect();
        self.write_html_and_images(&account_id, &clean_name, images)?;
        self.read_signature(&account_id, hints)
    }

    /// Saves the signature from the editor (#11452) and switches the account
    /// to HTML. `images` are images newly inserted in the editor
    /// (`compose_document::prepare_image`); the ones already stored stay
    /// as long as the document points to them.
    pub async fn set_signature_document(
        &self,
        account_id: String,
        document: crate::compose_document::ComposeDocument,
        images: Vec<crate::compose_document::ComposeImage>,
    ) -> Result<Signature> {
        if document.is_empty() {
            self.write_html_and_images(&account_id, "", Vec::new())?;
            return self.read_signature(&account_id, Vec::new());
        }
        let html = crate::compose_document::as_html_body(&document);
        let mut hints = Vec::new();
        let mut new_ones = Vec::new();
        for image in images {
            match validate_image(&image.file_name, &image.content) {
                Ok(_) => new_ones.push(SignatureImage {
                    content_id: image.content_id,
                    file_name: crate::attachment::safe_file_name(&image.file_name),
                    media_type: image.media_type,
                    content: image.content,
                }),
                Err(error) => hints.push(error.to_string()),
            }
        }
        let existing = self.read_signature_images(&account_id)?;
        let clean_name = sanitize_signature(&html, &mut hints);
        let known: HashSet<String> = existing
            .iter()
            .chain(new_ones.iter())
            .map(|image| image.content_id.clone())
            .collect();
        let (clean_name, _) = remove_unusable_sources(&clean_name, &known, &mut hints);
        if clean_name.len() > HTML_MAX {
            return Err(CoreError::InvalidInput {
                reason: format!(
                    "Die Signatur ist {} KB groß. Mehr als {} KB braucht keine Signatur.",
                    clean_name.len() / 1024,
                    HTML_MAX / 1024
                ),
            });
        }
        let images = existing.into_iter().chain(new_ones).collect();
        // Also switches the account to HTML.
        self.write_html_and_images(&account_id, &clean_name, images)?;
        self.read_signature(&account_id, hints)
    }

    /// How new mails of the account start: formatted (`true`) or as
    /// plain text. Applies to the next compose template.
    pub async fn set_compose_format(&self, account_id: String, formatted: bool) -> Result<()> {
        let present = self
            .store()?
            .write_formatted(&account_id, formatted)
            .map_err(store_error)?;
        if !present {
            return Err(no_account(&account_id));
        }
        Ok(())
    }

    pub async fn compose_format(&self, account_id: String) -> Result<bool> {
        self.read_compose_format(&account_id)
    }

    /// Inserts an image at the end of the HTML signature and switches the account to
    /// HTML. Only PNG, JPEG and GIF — all mail programs show those.
    pub async fn insert_signature_image(
        &self,
        account_id: String,
        file: DraftFile,
    ) -> Result<Signature> {
        let file_name = crate::attachment::safe_file_name(&file.file_name);
        let checked = validate_image(&file_name, &file.content)?;
        let row = self
            .store()?
            .signature_row(&account_id)
            .map_err(store_error)?
            .ok_or_else(|| no_account(&account_id))?;
        let mut images = self.read_signature_images(&account_id)?;
        let content_id = new_content_id();
        let marker = img_tag(&content_id, &file_name, checked.width, checked.height);
        let html = match row.html.filter(|html| !html.trim().is_empty()) {
            Some(html) => format!("{html}\n<p>{marker}</p>"),
            None => format!("<p>{marker}</p>"),
        };
        images.push(SignatureImage {
            content_id,
            file_name,
            media_type: checked.media_type.to_owned(),
            content: file.content,
        });
        self.write_html_and_images(&account_id, &html, images)?;
        self.read_signature(&account_id, Vec::new())
    }

    /// Fetches the images that the HTML signature still loads from remote servers
    /// once and embeds them. Many recipients block remote images;
    /// embedded ones they show. Whatever does not arrive or is no good stays
    /// remote and is listed in `hints`.
    pub async fn adopt_signature_images(&self, account_id: String) -> Result<Signature> {
        let row = self
            .store()?
            .signature_row(&account_id)
            .map_err(store_error)?
            .ok_or_else(|| no_account(&account_id))?;
        let Some(html) = row.html else {
            return self.read_signature(&account_id, Vec::new());
        };
        let addresses: Vec<String> = {
            let mut seen = HashSet::new();
            img_sources(&html)
                .into_iter()
                .filter(|source| is_remote(source))
                .filter(|source| seen.insert(source.clone()))
                .collect()
        };
        let mut hints = Vec::new();
        let mut replaced: Vec<(String, String)> = Vec::new();
        let mut images = self.read_signature_images(&account_id)?;
        for address in addresses {
            let fetched = match mail_proto::image::fetch(&address).await {
                Ok(fetched) => fetched,
                Err(error) => {
                    hints.push(format!("{address}: nicht geladen ({error})"));
                    continue;
                }
            };
            let file_name = file_name_from_address(&address);
            match validate_image(&file_name, &fetched.0) {
                Ok(checked) => {
                    let content_id = new_content_id();
                    images.push(SignatureImage {
                        content_id: content_id.clone(),
                        file_name,
                        media_type: checked.media_type.to_owned(),
                        content: fetched.0,
                    });
                    replaced.push((address, content_id));
                }
                Err(error) => hints.push(format!("{address}: {error}")),
            }
        }
        if !replaced.is_empty() {
            let new = replace_img_sources(&html, |source| {
                replaced
                    .iter()
                    .find(|(address, _)| address == source.trim())
                    .map(|(_, cid)| Some(format!("cid:{cid}")))
            });
            self.write_html_and_images(&account_id, &new, images)?;
            hints.insert(
                0,
                match replaced.len() {
                    1 => "1 Bild eingebettet.".to_owned(),
                    n => format!("{n} Bilder eingebettet."),
                },
            );
        }
        self.read_signature(&account_id, hints)
    }
}

impl Core {
    pub(crate) fn read_compose_format(&self, account_id: &str) -> Result<bool> {
        self.store()?
            .formatted(account_id)
            .map_err(store_error)?
            .ok_or_else(|| no_account(account_id))
    }

    fn read_signature_images(&self, account_id: &str) -> Result<Vec<SignatureImage>> {
        Ok(self
            .store()?
            .signature_images(account_id)
            .map_err(store_error)?
            .into_iter()
            .map(|row| SignatureImage {
                content_id: row.content_id,
                file_name: row.filename,
                media_type: row.media_type,
                content: row.content,
            })
            .collect())
    }

    /// Writes HTML and images. Images the HTML does not point to (any more)
    /// are dropped — otherwise the table would grow with every insertion.
    fn write_html_and_images(
        &self,
        account_id: &str,
        html: &str,
        images: Vec<SignatureImage>,
    ) -> Result<()> {
        let used: HashSet<String> = cid_links(html);
        let rows: Vec<SignatureImageRow> = images
            .into_iter()
            .filter(|image| used.contains(&image.content_id))
            .map(|image| SignatureImageRow {
                content_id: image.content_id,
                filename: image.file_name,
                media_type: image.media_type,
                content: image.content,
            })
            .collect();
        let html = html.trim();
        let present = self
            .store()?
            .write_signature_html(account_id, (!html.is_empty()).then_some(html), &rows)
            .map_err(store_error)?;
        if !present {
            return Err(no_account(account_id));
        }
        Ok(())
    }

    fn read_signature(&self, account_id: &str, hints: Vec<String>) -> Result<Signature> {
        let row = self
            .store()?
            .signature_row(account_id)
            .map_err(store_error)?
            .ok_or_else(|| no_account(account_id))?;
        let images = self.read_signature_images(account_id)?;
        Ok(signature_from(row, images, hints))
    }

    /// What is inserted when a mail is built: the HTML signature of the
    /// account, if it applies, is not empty and the mail is to have it.
    pub(crate) fn signature_part(
        &self,
        account_id: &str,
        with_signature: bool,
    ) -> Result<Option<SignaturePart>> {
        if !with_signature {
            return Ok(None);
        }
        let Some(row) = self
            .store()?
            .signature_row(account_id)
            .map_err(store_error)?
        else {
            return Ok(None);
        };
        if row.kind != "html" {
            return Ok(None);
        }
        let Some(html) = row.html.filter(|html| !html.trim().is_empty()) else {
            return Ok(None);
        };
        let used = cid_links(&html);
        let images = self
            .read_signature_images(account_id)?
            .into_iter()
            .filter(|image| used.contains(&image.content_id))
            .collect();
        Ok(Some(SignaturePart {
            text_version: text_version(&html),
            html,
            images,
        }))
    }
}

fn signature_from(row: SignatureRow, images: Vec<SignatureImage>, hints: Vec<String>) -> Signature {
    let html = row.html.filter(|html| !html.trim().is_empty());
    let text_version = html.as_deref().map(text_version).unwrap_or_default();
    let remote_images = html
        .as_deref()
        .map(|html| img_sources(html).iter().filter(|q| is_remote(q)).count() as u32)
        .unwrap_or(0);
    Signature {
        kind: if row.kind == "html" {
            SignatureKind::Html
        } else {
            SignatureKind::Text
        },
        text: row.text,
        html,
        images,
        text_version,
        remote_images,
        hints,
    }
}

fn kind_as_text(kind: SignatureKind) -> &'static str {
    match kind {
        SignatureKind::Text => "text",
        SignatureKind::Html => "html",
    }
}

fn no_account(account_id: &str) -> CoreError {
    CoreError::NotFound {
        what: format!("Konto {account_id}"),
    }
}

fn new_content_id() -> String {
    format!("{CID_PREFIX}{}@rustymail", uuid::Uuid::new_v4().simple())
}

/// Sanitizes pasted signature HTML. What was removed is afterwards
/// listed as one sentence in `hints`.
pub(crate) fn sanitize_signature(html: &str, hints: &mut Vec<String>) -> String {
    let mut removed: Vec<&str> = Vec::new();

    let body_part = body_content(html);
    let without_comments = remove_comments(&body_part);
    let mut text = without_comments.clone();
    for element in ["style", "title", "head"] {
        let before = text.len();
        text = remove_element(&text, element);
        if text.len() != before && element == "style" {
            removed.push("Stilblöcke (<style>)");
        }
    }
    let before = text.clone();
    let text = body::sanitize(&text);
    if text != before {
        removed.push("Skripte, Formulare, Rahmen oder Ereignis-Attribute");
    }
    let (text, foreign_css) = remove_remote_urls(&text);
    if foreign_css {
        removed.push("Verweise auf fremdes CSS oder Hintergrundbilder");
    }
    let (text, dangerous) = defuse_dangerous_styles(&text);
    if dangerous {
        removed.push("CSS-Ausdrücke und festgesetzte Positionen");
    }
    // Frame of a whole document that remained without <body>.
    let text = remove_tags(&text, &["html", "/html", "body", "/body", "!doctype"]);
    if !removed.is_empty() {
        hints.push(format!(
            "Beim Bereinigen entfernt: {}. Empfänger blockieren so etwas ohnehin.",
            removed.join(", ")
        ));
    }
    text.trim().to_owned()
}

/// For a whole document, only the content of `<body>`.
fn body_content(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let Some(start) = lower.find("<body") else {
        return html.to_owned();
    };
    let Some(end_tag) = lower[start..].find('>') else {
        return html.to_owned();
    };
    let content_start = start + end_tag + 1;
    let content_end = lower
        .rfind("</body")
        .filter(|&position| position >= content_start)
        .unwrap_or(html.len());
    html[content_start..content_end].to_owned()
}

fn remove_comments(html: &str) -> String {
    let mut clean_name = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        clean_name.push_str(&rest[..start]);
        match rest[start + 4..].find("-->") {
            Some(end) => rest = &rest[start + 4 + end + 3..],
            None => {
                rest = "";
            }
        }
    }
    clean_name.push_str(rest);
    clean_name
}

/// Removes an element with its content, all occurrences, regardless of
/// upper and lower case.
fn remove_element(html: &str, element: &str) -> String {
    let mut clean_name = String::with_capacity(html.len());
    let mut rest = html;
    let pending = format!("<{element}");
    let closing_tag = format!("</{element}");
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find(&pending).filter(|&position| {
            lower[position + pending.len()..]
                .chars()
                .next()
                .is_none_or(|z| z.is_ascii_whitespace() || z == '>' || z == '/')
        }) else {
            clean_name.push_str(rest);
            return clean_name;
        };
        clean_name.push_str(&rest[..start]);
        rest = match lower[start..].find(&closing_tag) {
            Some(end) => {
                let to = start + end;
                match lower[to..].find('>') {
                    Some(closing) => &rest[to + closing + 1..],
                    None => "",
                }
            }
            // Without an end: better drop the rest than leave half the CSS
            // standing as text.
            None => "",
        };
    }
}

/// Removes single tags (without content), e.g. `<html …>` and `</body>`.
fn remove_tags(html: &str, names: &[&str]) -> String {
    let mut clean_name = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        clean_name.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find('>').map(|e| e + 1).unwrap_or(rest.len());
        let marker = &rest[..end];
        let name: String = marker[1..]
            .chars()
            .take_while(|z| !z.is_ascii_whitespace() && *z != '>')
            .collect::<String>()
            .to_ascii_lowercase();
        if !names.contains(&name.as_str()) {
            clean_name.push_str(marker);
        }
        rest = &rest[end..];
    }
    clean_name.push_str(rest);
    clean_name
}

/// `url(…)` to anything except `cid:` becomes `none`; `@import` is dropped.
/// Returns whether something was removed.
fn remove_remote_urls(html: &str) -> (String, bool) {
    let mut clean_name = String::with_capacity(html.len());
    let mut rest = html;
    let mut changed = false;
    loop {
        let lower = rest.to_ascii_lowercase();
        let next = [lower.find("url("), lower.find("@import")]
            .into_iter()
            .flatten()
            .min();
        let Some(start) = next else {
            clean_name.push_str(rest);
            return (clean_name, changed);
        };
        clean_name.push_str(&rest[..start]);
        if lower[start..].starts_with("@import") {
            // Up to the end of the rule.
            let end = lower[start..]
                .find([';', '"', '\'', '>'])
                .map(|e| start + e + usize::from(lower.as_bytes()[start + e] == b';'))
                .unwrap_or(rest.len());
            rest = &rest[end..];
            changed = true;
            continue;
        }
        let end = lower[start..]
            .find(')')
            .map(|e| start + e + 1)
            .unwrap_or(rest.len());
        let content = lower[start + 4..end.saturating_sub(1).max(start + 4)]
            .trim()
            .trim_matches(['"', '\'', ' '])
            .to_owned();
        if content.starts_with("cid:") {
            clean_name.push_str(&rest[start..end]);
        } else {
            clean_name.push_str("none");
            changed = true;
        }
        rest = &rest[end..];
    }
}

/// Whatever in a `style` does something other than styling: old
/// IE expressions (`expression(…)`, `behavior`, `-moz-binding`) run code;
/// `position:fixed`/`absolute` puts the signature over the text of the
/// mail. Inline styles themselves stay — font, colour and
/// table widths of every signature from Outlook or a generator depend on them.
fn defuse_dangerous_styles(html: &str) -> (String, bool) {
    let mut out = String::with_capacity(html.len());
    let mut changed = false;
    let mut rest = html;
    let mut in_tag = false;
    while let Some(position) = rest.find(['<', '>', 's', 'S']) {
        let chars = rest.as_bytes()[position];
        match chars {
            b'<' => in_tag = true,
            b'>' => in_tag = false,
            _ => {}
        }
        let before = position
            .checked_sub(1)
            .map(|front| rest.as_bytes()[front].is_ascii_whitespace())
            .unwrap_or(false);
        let is_style = in_tag
            && before
            && rest[position..].len() >= 6
            && rest[position..position + 6].eq_ignore_ascii_case("style=");
        if !is_style {
            out.push_str(&rest[..=position]);
            rest = &rest[position + 1..];
            continue;
        }
        let value_from = position + 6;
        let (value_start, value_end) = match rest.as_bytes().get(value_from) {
            Some(&quote @ (b'"' | b'\'')) => {
                let end = rest[value_from + 1..]
                    .find(quote as char)
                    .map(|e| value_from + 1 + e)
                    .unwrap_or(rest.len());
                (value_from + 1, end)
            }
            _ => {
                let end = rest[value_from..]
                    .find(|z: char| z.is_ascii_whitespace() || z == '>')
                    .map(|e| value_from + e)
                    .unwrap_or(rest.len());
                (value_from, end)
            }
        };
        let (new, different) = defuse_style(&rest[value_start..value_end]);
        changed |= different;
        out.push_str(&rest[..value_start]);
        out.push_str(&new);
        rest = &rest[value_end..];
    }
    out.push_str(rest);
    (out, changed)
}

/// The value of a `style` attribute, defused.
fn defuse_style(style: &str) -> (String, bool) {
    let mut text = style.to_owned();
    let mut changed = false;
    // `expression(` up to the matching parenthesis.
    loop {
        let lower = text.to_ascii_lowercase();
        let Some(start) = lower.find("expression(") else {
            break;
        };
        let mut depth = 0usize;
        let mut end = text.len();
        for (position, chars) in lower[start..].char_indices() {
            match chars {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = start + position + 1;
                        break;
                    }
                }
                '"' | '\'' | '>' => {
                    end = start + position;
                    break;
                }
                _ => {}
            }
        }
        text.replace_range(start..end, "none");
        changed = true;
    }
    // Properties whose value must go up to `;` or the end of the attribute.
    for property in ["behavior", "-moz-binding"] {
        loop {
            let lower = text.to_ascii_lowercase();
            let Some(start) = lower
                .find(&format!("{property}:"))
                .or_else(|| lower.find(&format!("{property} :")))
            else {
                break;
            };
            let end = lower[start..]
                .find([';', '"', '\'', '>'])
                .map(|e| start + e + usize::from(lower.as_bytes()[start + e] == b';'))
                .unwrap_or(text.len());
            text.replace_range(start..end, "");
            changed = true;
        }
    }
    // position: fixed / absolute → static.
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    loop {
        let lower = rest.to_ascii_lowercase();
        let Some(start) = lower.find("position") else {
            out.push_str(rest);
            break;
        };
        let to = &lower[start + "position".len()..];
        let colon = to.len() - to.trim_start().len();
        let value_from = if to[colon..].starts_with(':') {
            Some(start + "position".len() + colon + 1)
        } else {
            None
        };
        let Some(value_from) = value_from else {
            out.push_str(&rest[..start + "position".len()]);
            rest = &rest[start + "position".len()..];
            continue;
        };
        let value = lower[value_from..].trim_start();
        let empty = lower[value_from..].len() - value.len();
        let replace = ["fixed", "absolute"]
            .into_iter()
            .find(|kind| value.starts_with(kind));
        out.push_str(&rest[..value_from + empty]);
        match replace {
            Some(kind) => {
                out.push_str("static");
                rest = &rest[value_from + empty + kind.len()..];
                changed = true;
            }
            None => rest = &rest[value_from + empty..],
        }
    }
    (out, changed)
}

/// The `src` of all `<img>`, in order.
pub(crate) fn img_sources(html: &str) -> Vec<String> {
    let mut sources = Vec::new();
    replace_img_sources(html, |source| {
        sources.push(source.to_owned());
        None
    });
    sources
}

/// Goes through all `<img>` and lets `replace` decide about their `src`:
/// `None` leaves it, `Some(Some(new))` replaces it, `Some(None)` removes the
/// whole image.
fn replace_img_sources(
    html: &str,
    mut replace: impl FnMut(&str) -> Option<Option<String>>,
) -> String {
    let mut clean_name = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        clean_name.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = tag_end(rest);
        let marker = &rest[..end];
        rest = &rest[end..];
        let is_img = marker.len() > 4
            && marker[1..4].eq_ignore_ascii_case("img")
            && marker[4..]
                .chars()
                .next()
                .is_some_and(|z| z.is_ascii_whitespace() || z == '/' || z == '>');
        if !is_img {
            clean_name.push_str(marker);
            continue;
        }
        match attribute_value(marker, "src") {
            Some((from, until)) => match replace(&resolve_entities(&marker[from..until])) {
                None => clean_name.push_str(marker),
                Some(None) => {}
                Some(Some(new)) => {
                    clean_name.push_str(&marker[..from]);
                    clean_name.push_str(&new.replace('"', "&quot;"));
                    clean_name.push_str(&marker[until..]);
                }
            },
            None => clean_name.push_str(marker),
        }
    }
    clean_name.push_str(rest);
    clean_name
}

/// The end of a tag: the first `>` outside quotation marks.
/// `data:` addresses contain no `>`, but alt texts sometimes do.
fn tag_end(rest: &str) -> usize {
    let mut quote_mark: Option<u8> = None;
    for (position, chars) in rest.bytes().enumerate() {
        match (quote_mark, chars) {
            (None, b'"' | b'\'') => quote_mark = Some(chars),
            (Some(a), z) if a == z => quote_mark = None,
            (None, b'>') => return position + 1,
            _ => {}
        }
    }
    rest.len()
}

/// Where the value of the attribute `name` is in the tag (without
/// quotation marks).
fn attribute_value(marker: &str, name: &str) -> Option<(usize, usize)> {
    let bytes = marker.as_bytes();
    let lower = marker.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(hit) = lower[search_from..].find(name) {
        let position = search_from + hit;
        search_from = position + name.len();
        let before_ok = position > 0 && bytes[position - 1].is_ascii_whitespace();
        if !before_ok {
            continue;
        }
        let mut run = position + name.len();
        while run < bytes.len() && bytes[run].is_ascii_whitespace() {
            run += 1;
        }
        if bytes.get(run) != Some(&b'=') {
            continue;
        }
        run += 1;
        while run < bytes.len() && bytes[run].is_ascii_whitespace() {
            run += 1;
        }
        return match bytes.get(run) {
            Some(&a @ (b'"' | b'\'')) => {
                let from = run + 1;
                let until = marker[from..].find(a as char).map(|e| from + e)?;
                Some((from, until))
            }
            Some(_) => {
                let from = run;
                let until = marker[from..]
                    .find(|z: char| z.is_ascii_whitespace() || z == '>')
                    .map(|e| from + e)
                    .unwrap_or(marker.len());
                Some((from, until))
            }
            None => None,
        };
    }
    None
}

fn resolve_entities(value: &str) -> String {
    value.replace("&amp;", "&").replace("&quot;", "\"")
}

fn is_remote(source: &str) -> bool {
    let lower = source.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

/// All Content-IDs the HTML points to.
fn cid_links(html: &str) -> HashSet<String> {
    let mut hits = HashSet::new();
    let lower = html.to_ascii_lowercase();
    let mut since = 0;
    while let Some(hit) = lower[since..].find("cid:") {
        let start = since + hit + 4;
        let end = html[start..]
            .find(|z: char| z == '"' || z == '\'' || z == ')' || z == '>' || z.is_whitespace())
            .map(|e| start + e)
            .unwrap_or(html.len());
        hits.insert(html[start..end].to_owned());
        since = end;
    }
    hits
}

/// `data:image/…;base64,…` in `<img>` becomes an image of the signature.
/// Whatever is not a usable image is dropped with a hint.
fn extract_data_images(html: &str, hints: &mut Vec<String>) -> (String, Vec<SignatureImage>) {
    extract_data_images_with(html, hints, CID_PREFIX)
}

/// Like `extract_data_images`, with its own prefix for the Content-IDs
/// (images in the text of a mail instead of in the signature).
pub(crate) fn extract_data_images_with(
    html: &str,
    hints: &mut Vec<String>,
    prefix: &str,
) -> (String, Vec<SignatureImage>) {
    let mut images = Vec::new();
    let new = replace_img_sources(html, |source| {
        let source = source.trim();
        if !source
            .get(..5)
            .is_some_and(|a| a.eq_ignore_ascii_case("data:"))
        {
            return None;
        }
        let Some((header, data)) = source[5..].split_once(',') else {
            hints.push("Ein eingebettetes Bild war unlesbar und wurde entfernt.".into());
            return Some(None);
        };
        if !header.to_ascii_lowercase().ends_with(";base64") {
            hints.push("Ein eingebettetes Bild war unlesbar und wurde entfernt.".into());
            return Some(None);
        }
        let data: Vec<u8> = data.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let (content, broken) = mail_parser::Encoding::Base64.decode_checked(&data);
        if broken || content.is_empty() {
            hints.push("Ein eingebettetes Bild war unlesbar und wurde entfernt.".into());
            return Some(None);
        }
        let position = images.len() + 1;
        let extension = match header.to_ascii_lowercase().as_str() {
            k if k.contains("png") => "png",
            k if k.contains("gif") => "gif",
            _ => "jpg",
        };
        let file_name = format!("bild-{position}.{extension}");
        match validate_image(&file_name, &content) {
            Ok(checked) => {
                let content_id = format!("{prefix}{}@rustymail", uuid::Uuid::new_v4().simple());
                images.push(SignatureImage {
                    content_id: content_id.clone(),
                    file_name,
                    media_type: checked.media_type.to_owned(),
                    content: content.into_owned(),
                });
                Some(Some(format!("cid:{content_id}")))
            }
            Err(error) => {
                hints.push(format!("Ein eingebettetes Bild wurde entfernt: {error}"));
                Some(None)
            }
        }
    });
    (new, images)
}

/// Images with a source that works nowhere (`file:`, relative
/// paths, `javascript:`) are dropped.
fn remove_unusable_sources(
    html: &str,
    known: &HashSet<String>,
    hints: &mut Vec<String>,
) -> (String, usize) {
    let mut gone = 0;
    let new = replace_img_sources(html, |source| {
        let source = source.trim();
        let lower = source.to_ascii_lowercase();
        // `cid:` only if the image exists here. Outlook writes
        // `cid:image001.png@…` for images it sends along itself — those
        // do not exist here.
        let own = lower.starts_with("cid:") && known.contains(&source[4..]);
        if own || is_remote(&lower) {
            None
        } else {
            gone += 1;
            Some(None)
        }
    });
    if gone > 0 {
        hints.push(format!(
            "{gone} Bild(er) mit einer Quelle, die beim Empfänger nicht funktioniert \
             (Datei auf diesem Rechner, relativer Pfad), entfernt. Bitte über „Bild einfügen“ \
             neu einfügen."
        ));
    }
    (new, gone)
}

/// The signature as plain text for the `text/plain` part: the text of the blocks,
/// images left out.
pub(crate) fn text_version(html: &str) -> String {
    let document = document::from_html(html);
    let mut rows: Vec<String> = Vec::new();
    for block in &document.blocks {
        match block {
            Block::Paragraph { sections, .. } | Block::Heading { sections, .. } => {
                rows.push(sections.iter().map(|a| a.text.as_str()).collect());
            }
            Block::ListItem { sections, .. } => {
                rows.push(format!(
                    "• {}",
                    sections.iter().map(|a| a.text.as_str()).collect::<String>()
                ));
            }
            Block::TableRow { cells, .. } => {
                for cell in cells {
                    rows.push(cell.clone());
                }
            }
            Block::ComposeImage { .. } | Block::Divider => {}
        }
    }
    // Images in table cells appear there as "[alt text]".
    let image_texts: HashSet<String> = img_alt_texts(html)
        .into_iter()
        .map(|old| format!("[{}]", old.trim()))
        .collect();
    rows.iter()
        .flat_map(|row| row.lines())
        .map(|row| row.trim_end().to_owned())
        .filter(|row| !row.trim().is_empty() && !image_texts.contains(row.trim()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The alt texts of all `<img>`.
fn img_alt_texts(html: &str) -> Vec<String> {
    let mut alts = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let end = tag_end(rest);
        let marker = &rest[..end];
        if marker.len() > 4
            && marker[1..4].eq_ignore_ascii_case("img")
            && let Some((from, until)) = attribute_value(marker, "alt")
        {
            alts.push(resolve_entities(&marker[from..until]));
        }
        rest = &rest[end.max(1)..];
    }
    alts
}

/// An `<img>` tag for an inserted image. Width and height are
/// included, otherwise Outlook shows a Retina logo at double size.
fn img_tag(content_id: &str, file_name: &str, width: u32, height: u32) -> String {
    let (width, height) = if width > MAX_DISPLAY_WIDTH {
        let new_height =
            (u64::from(height) * u64::from(MAX_DISPLAY_WIDTH) / u64::from(width.max(1))) as u32;
        (MAX_DISPLAY_WIDTH, new_height.max(1))
    } else {
        (width, height)
    };
    let old = file_name
        .rsplit_once('.')
        .map(|(name, _)| name)
        .unwrap_or(file_name)
        .replace(['"', '<', '>', '&'], "");
    format!(
        r#"<img src="cid:{content_id}" alt="{old}" width="{width}" height="{height}" style="display:block;border:0">"#
    )
}

fn file_name_from_address(address: &str) -> String {
    let path = address.split(['?', '#']).next().unwrap_or(address);
    let name = path.rsplit('/').next().unwrap_or("bild");
    let name = crate::attachment::safe_file_name(name);
    if name.trim().is_empty() {
        "bild".to_owned()
    } else {
        name
    }
}

/// What validating an image found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Checked {
    pub media_type: &'static str,
    pub width: u32,
    pub height: u32,
}

/// Validates an image for the signature: format, file size, pixel size. The
/// format comes from the first bytes, not from the extension.
pub(crate) fn validate_image(file_name: &str, content: &[u8]) -> Result<Checked> {
    let input = |reason: String| CoreError::InvalidInput { reason };
    if content.len() > SIGNATURE_IMAGE_MAX {
        return Err(input(format!(
            "„{file_name}“ ist {} KB groß. Ein Bild in der Signatur darf höchstens {} KB \
             haben — sie geht mit jeder Mail mit. Bitte verkleinern.",
            content.len() / 1024,
            SIGNATURE_IMAGE_MAX / 1024
        )));
    }
    let Some((media_type, width, height)) = image_dimensions(content) else {
        return Err(input(format!(
            "„{file_name}“ ist kein PNG-, JPEG- oder GIF-Bild. Andere Formate (SVG, WebP, \
             HEIC) zeigen viele Mailprogramme nicht an."
        )));
    };
    if width == 0 || height == 0 {
        return Err(input(format!("„{file_name}“ hat keine Bildgröße.")));
    }
    if width > SIGNATURE_IMAGE_PIXELS_MAX || height > SIGNATURE_IMAGE_PIXELS_MAX {
        return Err(input(format!(
            "„{file_name}“ ist {width} × {height} Pixel groß. Für eine Signatur genügen wenige \
             hundert; höchstens {SIGNATURE_IMAGE_PIXELS_MAX} Pixel je Seite. Bitte verkleinern."
        )));
    }
    Ok(Checked {
        media_type,
        width,
        height,
    })
}

/// Format and pixel size from the file header — PNG, GIF, JPEG. Without an
/// image library: the core needs only these three numbers.
pub(crate) fn image_dimensions(content: &[u8]) -> Option<(&'static str, u32, u32)> {
    let be32 = |position: usize| -> Option<u32> {
        Some(u32::from_be_bytes(
            content.get(position..position + 4)?.try_into().ok()?,
        ))
    };
    if content.starts_with(b"\x89PNG\r\n\x1a\n") && content.get(12..16) == Some(b"IHDR") {
        return Some(("image/png", be32(16)?, be32(20)?));
    }
    if content.starts_with(b"GIF87a") || content.starts_with(b"GIF89a") {
        let le16 = |position: usize| -> Option<u32> {
            Some(u32::from(u16::from_le_bytes(
                content.get(position..position + 2)?.try_into().ok()?,
            )))
        };
        return Some(("image/gif", le16(6)?, le16(8)?));
    }
    if content.starts_with(&[0xFF, 0xD8]) {
        let be16 = |position: usize| -> Option<u32> {
            Some(u32::from(u16::from_be_bytes(
                content.get(position..position + 2)?.try_into().ok()?,
            )))
        };
        let mut position = 2;
        while position + 4 <= content.len() {
            if content[position] != 0xFF {
                return None;
            }
            let marker = content[position + 1];
            // Fill bytes
            if marker == 0xFF {
                position += 1;
                continue;
            }
            // Markers without length.
            if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
                position += 2;
                continue;
            }
            let length = be16(position + 2)? as usize;
            let is_sof = (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
            if is_sof {
                let height = be16(position + 5)?;
                let width = be16(position + 7)?;
                return Some(("image/jpeg", width, height));
            }
            if marker == 0xD9 || marker == 0xDA || length < 2 {
                return None;
            }
            position += 2 + length;
        }
        return None;
    }
    None
}

/// Where in the text the quote starts — the signature belongs above it. Without a quote,
/// the end of the text.
///
/// Both UIs prefill the text field the same way (`vorbelegung`): when
/// forwarding the line "---------- Weitergeleitete Nachricht ----------",
/// when replying the attribution ("Am … schrieb …:") and below it the original
/// indented with ">". So what is looked for is the forward header or
/// the block of indented lines at the end together with the line before it, if it ends
/// in ":". Whoever replies between the quotes gets the signature above
/// the last block — where, in this way of writing, the end is.
pub(crate) fn quote_start(text: &str) -> usize {
    const FORWARD: &str = "---------- Weitergeleitete Nachricht ----------";
    let mut starts: Vec<(usize, &str)> = Vec::new();
    let mut position = 0;
    for row in text.split_inclusive('\n') {
        starts.push((position, row.trim_end_matches(['\n', '\r'])));
        position += row.len();
    }
    if let Some((start, _)) = starts.iter().find(|(_, row)| row.trim() == FORWARD) {
        return *start;
    }
    // From the back: empty lines and indented lines belong to the quote.
    let mut first = starts.len();
    let mut indented = false;
    while first > 0 {
        let row = starts[first - 1].1;
        if row.starts_with('>') {
            indented = true;
        } else if !row.trim().is_empty() {
            break;
        }
        first -= 1;
    }
    if !indented {
        return text.len();
    }
    // Empty lines above the quote belong to the own text.
    while first < starts.len() && starts[first].1.trim().is_empty() {
        first += 1;
    }
    if first > 0 && starts[first - 1].1.trim_end().ends_with(':') {
        first -= 1;
    }
    starts.get(first).map_or(text.len(), |(start, _)| *start)
}

/// The own text as simple HTML: escaped, paragraphs, line breaks,
/// lines indented with ">" as `<blockquote type="cite">` — that way
/// all programs show them as a quote.
pub(crate) fn html_from_text(text: &str) -> String {
    let rows: Vec<&str> = text.lines().collect();
    let mut html = String::with_capacity(text.len() + 64);
    lines_as_html(&rows, &mut html);
    html
}

fn lines_as_html(rows: &[&str], html: &mut String) {
    let mut position = 0;
    while position < rows.len() {
        if rows[position].starts_with('>') {
            let mut end = position;
            let mut inner: Vec<&str> = Vec::new();
            while end < rows.len() && rows[end].starts_with('>') {
                let without = &rows[end][1..];
                inner.push(without.strip_prefix(' ').unwrap_or(without));
                end += 1;
            }
            html.push_str(
                "<blockquote type=\"cite\" style=\"margin:0 0 0 .8ex;border-left:2px solid \
                 #ccc;padding-left:1ex\">",
            );
            lines_as_html(&inner, html);
            html.push_str("</blockquote>");
            position = end;
            continue;
        }
        // A paragraph: up to the next empty or indented line.
        if rows[position].trim().is_empty() {
            position += 1;
            continue;
        }
        let mut end = position;
        while end < rows.len() && !rows[end].trim().is_empty() && !rows[end].starts_with('>') {
            end += 1;
        }
        html.push_str("<p style=\"margin:0 0 1em 0\">");
        let paragraph: Vec<String> = rows[position..end].iter().map(|row| escape(row)).collect();
        html.push_str(&paragraph.join("<br>\n"));
        html.push_str("</p>\n");
        position = end;
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut empty_before = false;
    for chars in text.chars() {
        match chars {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            // Several spaces stay visible (indentation in lists).
            ' ' if empty_before => out.push_str("&nbsp;"),
            '\t' => out.push_str("&nbsp;&nbsp;&nbsp;&nbsp;"),
            other => out.push(other),
        }
        empty_before = chars == ' ';
    }
    out
}

/// The whole HTML of a mail: own text, signature, quote.
pub(crate) fn html_with_signature(text: &str, signature: &SignaturePart) -> String {
    let limit = quote_start(text);
    let (own, quote) = text.split_at(limit);
    let mut html = String::from(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\"></head>\
         <body style=\"font-family:sans-serif\">\n",
    );
    html.push_str(&html_from_text(own));
    html.push_str(&format!(
        "<div class=\"rustymail-signatur\" {MARKER}=\"1\">\n{}\n</div>\n",
        narrow_images(&signature.html)
    ));
    if !quote.trim().is_empty() {
        html.push_str("<br>\n");
        html.push_str(&html_from_text(quote));
    }
    html.push_str("</body></html>\n");
    html
}

/// Every image of the signature gets `max-width:100%;height:auto` — in addition
/// to `width`/`height`, which programs without CSS (Outlook) need. On a
/// narrow screen a 480-pixel-wide logo otherwise runs off to the right.
/// Set when sending, not when saving: that way it also applies to
/// signatures that are already stored.
pub(crate) fn narrow_images(html: &str) -> String {
    const NARROW: &str = "max-width:100%;height:auto";
    let mut out = String::with_capacity(html.len() + 64);
    let mut rest = html;
    while let Some(start) = rest.to_ascii_lowercase().find("<img") {
        let end = start + tag_end(&rest[start..]) - 1;
        if rest.as_bytes()[end] != b'>' {
            // Not closed: leave it as it is.
            break;
        }
        // `end` points at the `>`; a `/` before it stays at the end.
        let mut tag = rest[start..end].to_owned();
        let closing = if tag.ends_with('/') {
            tag.pop();
            "/>"
        } else {
            ">"
        };
        let lower = tag.to_ascii_lowercase();
        if !lower.contains("max-width") {
            match attribute_value(&tag, "style") {
                Some((value_start, value_end)) => {
                    let value = tag[value_start..value_end].trim_end().trim_end_matches(';');
                    let new = if value.trim().is_empty() {
                        NARROW.to_owned()
                    } else {
                        format!("{value};{NARROW}")
                    };
                    tag.replace_range(value_start..value_end, &new);
                }
                None => {
                    let without = tag.trim_end().len();
                    tag.truncate(without);
                    tag.push_str(&format!(" style=\"{NARROW}\""));
                }
            }
        }
        out.push_str(&rest[..start]);
        out.push_str(&tag);
        out.push_str(closing);
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The text part of a mail with an HTML signature: own text, delimiter,
/// text version of the signature, quote.
pub(crate) fn text_with_signature(text: &str, signature: &SignaturePart) -> String {
    let limit = quote_start(text);
    let (own, quote) = text.split_at(limit);
    let mut out = own.trim_end().to_owned();
    out.push_str("\n\n-- \n");
    out.push_str(&signature.text_version);
    if !quote.trim().is_empty() {
        out.push_str("\n\n");
        out.push_str(quote.trim_end());
    }
    out.push('\n');
    out
}

/// The counterpart of `text_with_signature` for a draft that is reopened
/// from the server: the text version of the signature is taken out, so that
/// it does not appear twice at the next save.
pub(crate) fn take_signature_out_of_text(text: &str) -> String {
    let limit = quote_start(text);
    let (own, quote) = text.split_at(limit);
    let delimiter = if own.starts_with("-- \n") {
        Some(0)
    } else {
        own.rfind("\n-- \n").map(|position| position + 1)
    };
    let Some(delimiter) = delimiter else {
        return text.to_owned();
    };
    let mut out = own[..delimiter].trim_end().to_owned();
    if !quote.trim().is_empty() {
        out.push_str("\n\n");
        out.push_str(quote.trim_end());
    }
    out
}

#[cfg(test)]
pub(crate) fn tests_png(width: u32, height: u32) -> Vec<u8> {
    tests::png(width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        data.extend(width.to_be_bytes());
        data.extend(height.to_be_bytes());
        data.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        data
    }

    #[test]
    fn script_and_onerror_are_removed() {
        let mut hints = Vec::new();
        let clean_name = sanitize_signature(
            r#"<p onclick="x()">Bastian</p><script>alert(1)</script><img src="cid:a" onerror="stehlen()"><a href="javascript:boese()">x</a><iframe src="https://fremd.de"></iframe><form action="https://fremd.de"><input name="a"></form>"#,
            &mut hints,
        );
        let lower = clean_name.to_lowercase();
        for gone in [
            "<script",
            "alert",
            "onerror",
            "stehlen",
            "onclick",
            "javascript:",
            "<iframe",
            "<form",
            "<input",
        ] {
            assert!(!lower.contains(gone), "{gone} remained: {clean_name}");
        }
        assert!(
            clean_name.contains("Bastian") && clean_name.contains("cid:a"),
            "{clean_name}"
        );
        assert_eq!(hints.len(), 1, "{hints:?}");
    }

    #[test]
    fn no_external_css_and_no_document_frame() {
        let mut hints = Vec::new();
        let clean_name = sanitize_signature(
            r#"<!DOCTYPE html><html><head><title>Sig</title><link rel="stylesheet" href="https://fremd.de/a.css"><style>@import url(https://fremd.de/b.css); p{color:red}</style></head><body><!--[if mso]><v:image src="https://fremd.de/c.png"/><![endif]--><table style="background:url('https://fremd.de/d.png')"><tr><td style="color:#333">Bastian Henneberg</td></tr></table></body></html>"#,
            &mut hints,
        );
        let lower = clean_name.to_lowercase();
        for gone in [
            "fremd.de", "<style", "@import", "<title", "<head", "<html", "<body", "<!--",
            "doctype", "<link",
        ] {
            assert!(!lower.contains(gone), "{gone} remained: {clean_name}");
        }
        assert!(clean_name.contains("Bastian Henneberg"), "{clean_name}");
        assert!(
            clean_name.contains("color:#333"),
            "inline style stays: {clean_name}"
        );
        assert!(!hints.is_empty());
    }

    #[test]
    fn dangerous_styles_are_removed_the_design_stays() {
        let mut hints = Vec::new();
        let clean_name = sanitize_signature(
            r#"<div style="position:fixed;top:0;left:0;width:100%;color:#c00">Über allem</div><p style="width: expression(alert(1)); font-size:12px">A</p><span style="behavior:url(x.htc);font-weight:bold">B</span><td style="-moz-binding: url('https://fremd.de/x.xml#y'); padding:4px">C</td>"#,
            &mut hints,
        );
        let lower = clean_name.to_lowercase();
        for gone in [
            "fixed",
            "expression",
            "alert",
            "behavior",
            "-moz-binding",
            "fremd.de",
        ] {
            assert!(!lower.contains(gone), "{gone} remained: {clean_name}");
        }
        for stays in [
            "color:#c00",
            "font-size:12px",
            "font-weight:bold",
            "padding:4px",
            "width:100%",
        ] {
            assert!(clean_name.contains(stays), "{stays} missing: {clean_name}");
        }
        assert!(clean_name.contains("position:static"), "{clean_name}");
        assert_eq!(hints.len(), 1, "{hints:?}");
        assert!(hints[0].contains("CSS-Ausdrücke"), "{hints:?}");

        // Counter-check: words in the text are not CSS.
        let mut hints = Vec::new();
        let text =
            r#"<p title="position:fixed">Unsere position: absolute Spitze, expression(gut).</p>"#;
        let clean_name = sanitize_signature(text, &mut hints);
        assert_eq!(clean_name, text);
        assert!(hints.is_empty(), "{hints:?}");
    }

    /// This is how a signature comes from Outlook ("Signaturen" folder, .htm):
    /// Word HTML with classes, `<o:p>`, conditional comments, inline styles
    /// on every cell and a logo as a relative path or `cid:image001`.
    #[test]
    fn a_signature_from_outlook_keeps_its_styling() {
        let raw = r##"<html xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office"><head><meta http-equiv=Content-Type content="text/html; charset=utf-8"><style><!-- p.MsoNormal {margin:0cm; font-size:11.0pt; font-family:"Calibri",sans-serif;} --></style><!--[if gte mso 9]><xml><o:shapedefaults v:ext="edit" spidmax="1026" /></xml><![endif]--></head><body lang=DE link="#0563C1" vlink="#954F72"><div class=WordSection1><table class=MsoNormalTable border=0 cellspacing=0 cellpadding=0 width=520 style='width:390.0pt;border-collapse:collapse'><tr><td width=140 valign=top style='width:105.0pt;padding:0cm 7.5pt 0cm 0cm'><p class=MsoNormal><img width=120 height=40 id="Bild_x0020_1" src="Signatur-Dateien/image001.png" alt="Peppermint Digital"></p></td><td valign=top style='border:none;border-left:solid #2E9C7A 1.5pt;padding:0cm 0cm 0cm 7.5pt'><p class=MsoNormal><b><span style='font-size:10.0pt;font-family:"Arial",sans-serif;color:#1F2937'>Bastian Henneberg<o:p></o:p></span></b></p><p class=MsoNormal><span style='font-size:9.0pt;font-family:"Arial",sans-serif;color:#6B7280'>Geschäftsführer · Peppermint Digital<o:p></o:p></span></p><p class=MsoNormal><span style='font-size:9.0pt;font-family:"Arial",sans-serif'><a href="https://peppermint-digital.de"><span style='color:#2E9C7A'>peppermint-digital.de</span></a><o:p></o:p></span></p><p class=MsoNormal><img width=16 height=16 src="cid:image002.png@01DB4F1A.2C3D4E50" alt="LinkedIn"></p></td></tr></table></div></body></html>"##;
        let mut hints = Vec::new();
        let clean_name = sanitize_signature(raw, &mut hints);
        let known = HashSet::new();
        let (clean_name, gone) = remove_unusable_sources(&clean_name, &known, &mut hints);

        // Styling stays: font, colour, widths, border of the cell.
        for stays in [
            "width:390.0pt",
            "border-left:solid #2E9C7A 1.5pt",
            "font-size:10.0pt",
            "color:#1F2937",
            "color:#6B7280",
            "width=520",
            "Bastian Henneberg",
            "Geschäftsführer · Peppermint Digital",
            r#"href="https://peppermint-digital.de""#,
        ] {
            assert!(clean_name.contains(stays), "{stays} missing: {clean_name}");
        }
        // Gone: the head with its stylesheet, the Word comments and the
        // two images that do not exist here (relative path, Outlook's
        // own cid) — they would show up as a broken image for the recipient.
        let lower = clean_name.to_lowercase();
        for gone in [
            "<style",
            "msonormal {",
            "<!--",
            "<html",
            "<head",
            "image001",
            "image002",
        ] {
            assert!(!lower.contains(gone), "{gone} remained: {clean_name}");
        }
        assert_eq!(gone, 2);
        assert!(
            hints.iter().any(|h| h.contains("Bild")),
            "the missing logo is reported: {hints:?}"
        );
        // The text version carries name and address.
        let text = text_version(&clean_name);
        assert!(text.contains("Bastian Henneberg"), "{text}");
        assert!(text.contains("peppermint-digital.de"), "{text}");
    }

    /// On a narrow screen the logo must not run off to the right.
    #[test]
    fn signature_images_are_narrowed_when_sent() {
        let html = r#"<p><img src="cid:a" width="480" height="120" style="display:block;border:0"></p><img src='cid:b' width=600><img src="cid:c" style="max-width:50%" /><p>Text mit <img im Satz></p>"#;
        let narrow = narrow_images(html);
        assert!(
            narrow.contains(r#"width="480" height="120" style="display:block;border:0;max-width:100%;height:auto">"#),
            "{narrow}"
        );
        assert!(
            narrow.contains(r#"<img src='cid:b' width=600 style="max-width:100%;height:auto">"#),
            "{narrow}"
        );
        // Whoever sets a maximum width themselves keeps it.
        assert!(
            narrow.contains(r#"<img src="cid:c" style="max-width:50%" />"#),
            "{narrow}"
        );
        assert_eq!(narrow.matches("max-width:100%").count(), 2 + 1, "{narrow}");
        // And it is in the sent HTML, also for signatures that are already stored.
        let part = SignaturePart {
            html: r#"<img src="cid:a" width="480" height="120">"#.into(),
            text_version: String::new(),
            images: Vec::new(),
        };
        let mail = html_with_signature("Hallo", &part);
        assert!(
            mail.contains(
                r#"<img src="cid:a" width="480" height="120" style="max-width:100%;height:auto">"#
            ),
            "{mail}"
        );
    }

    #[test]
    fn ordinary_signature_html_stays() {
        let raw = r#"<table cellpadding="0"><tr><td><img src="cid:logo" width="120" height="40" alt="Logo"></td><td style="font-family:Arial;color:#444"><b>Bastian</b><br><a href="https://peppermint.de">peppermint.de</a></td></tr></table>"#;
        let mut hints = Vec::new();
        assert_eq!(sanitize_signature(raw, &mut hints), raw);
        assert!(hints.is_empty(), "{hints:?}");
    }

    #[test]
    fn data_images_become_cid_images() {
        let image = png(120, 40);
        let base64 = {
            // Small Base64 encoder for the test.
            const Z: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut out = String::new();
            for piece in image.chunks(3) {
                let b = [
                    piece[0],
                    *piece.get(1).unwrap_or(&0),
                    *piece.get(2).unwrap_or(&0),
                ];
                let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
                for i in 0..4 {
                    if i <= piece.len() {
                        out.push(Z[((n >> (18 - 6 * i)) & 63) as usize] as char);
                    } else {
                        out.push('=');
                    }
                }
            }
            out
        };
        let mut hints = Vec::new();
        let (html, images) = extract_data_images(
            &format!(r#"<p>Gruss</p><img alt="Logo" src="data:image/png;base64,{base64}">"#),
            &mut hints,
        );
        assert_eq!(images.len(), 1, "{hints:?}");
        assert_eq!(images[0].content, image);
        assert_eq!(images[0].media_type, "image/png");
        assert!(
            html.contains(&format!("cid:{}", images[0].content_id)),
            "{html}"
        );
        assert!(!html.contains("data:"), "{html}");

        // Not an image: thrown out, with a hint.
        let mut hints = Vec::new();
        let (html, images) =
            extract_data_images(r#"<img src="data:image/png;base64,QUJD">"#, &mut hints);
        assert!(images.is_empty());
        assert!(!html.contains("<img"), "{html}");
        assert_eq!(hints.len(), 1);
    }

    #[test]
    fn images_are_validated() {
        let good = validate_image("logo.png", &png(240, 80)).expect("usable");
        assert_eq!(
            (good.media_type, good.width, good.height),
            ("image/png", 240, 80)
        );

        let too_wide = validate_image("foto.png", &png(4000, 3000)).expect_err("too wide");
        assert!(too_wide.to_string().contains("4000 × 3000"), "{too_wide}");

        let mut large = png(100, 100);
        large.resize(SIGNATURE_IMAGE_MAX + 1, 0);
        let too_large = validate_image("gross.png", &large).expect_err("too large");
        assert!(
            too_large.to_string().contains("höchstens 1024 KB"),
            "{too_large}"
        );

        let svg = validate_image("logo.svg", b"<svg xmlns='http://www.w3.org/2000/svg'/>")
            .expect_err("no SVG");
        assert!(svg.to_string().contains("kein PNG"), "{svg}");

        let gif = b"GIF89a\x40\x01\x20\x00rest";
        assert_eq!(
            image_dimensions(gif),
            Some(("image/gif", 320, 32)),
            "GIF: width and height in little endian"
        );
        // JPEG: SOI, APP0 (length 16), SOF0 with 480 × 120.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        jpeg.extend([0u8; 14]);
        jpeg.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x78, 0x01, 0xE0, 0x03]);
        assert_eq!(image_dimensions(&jpeg), Some(("image/jpeg", 480, 120)));
    }

    #[test]
    fn the_text_version_has_no_images_and_no_tags() {
        let text = text_version(
            r#"<table><tr><td><img src="cid:a" alt="Logo"></td><td><b>Bastian Henneberg</b><br>Peppermint Digital<br><a href="https://peppermint.de">peppermint.de</a></td></tr></table>"#,
        );
        assert!(!text.contains("Logo") && !text.contains('<'), "{text}");
        for part in ["Bastian Henneberg", "Peppermint Digital", "peppermint.de"] {
            assert!(text.contains(part), "{part} missing: {text}");
        }
    }

    #[test]
    fn the_quote_starts_at_the_attribution() {
        let text = "Danke!\n\nAm 13.12.2026 um 10:00 schrieb Kunde <k@x>:\n> Hallo\n>\n> Gruss";
        let limit = quote_start(text);
        assert_eq!(&text[..limit], "Danke!\n\n");
        let next = "Zur Info\n\n---------- Weitergeleitete Nachricht ----------\nVon: a@x\n\nText";
        assert_eq!(&next[..quote_start(next)], "Zur Info\n\n");
        let in_the_middle = "Nur Text\n> 5 Stück\nnoch mehr";
        assert_eq!(quote_start(in_the_middle), in_the_middle.len());
        assert_eq!(quote_start("Kein Zitat"), "Kein Zitat".len());
    }

    #[test]
    fn signature_above_the_quote_and_back() {
        let part = SignaturePart {
            html: "<p><b>Bastian</b></p>".into(),
            text_version: "Bastian\nPeppermint".into(),
            images: Vec::new(),
        };
        let text = "Danke & bis bald\n\nAm 13.12.2026 schrieb k@x:\n> <Hallo>";
        let plain = text_with_signature(text, &part);
        assert_eq!(
            plain,
            "Danke & bis bald\n\n-- \nBastian\nPeppermint\n\nAm 13.12.2026 schrieb k@x:\n> <Hallo>\n"
        );
        let html = html_with_signature(text, &part);
        let sig = html.find(MARKER).expect("signature");
        let quote = html.find("<blockquote").expect("quote");
        assert!(html.find("Danke &amp; bis bald").expect("text") < sig && sig < quote);
        assert!(html.contains("&lt;Hallo&gt;"), "escaped: {html}");

        // Out again: the text is again what was typed.
        assert_eq!(
            take_signature_out_of_text(&plain),
            "Danke & bis bald\n\nAm 13.12.2026 schrieb k@x:\n> <Hallo>"
        );
        // Without own text (new mail, only signature).
        let empty = text_with_signature("", &part);
        assert_eq!(take_signature_out_of_text(&empty), "");
    }

    #[test]
    fn nested_quotes_become_nested_blockquotes() {
        let html = html_from_text("> a\n>> b\n> c");
        assert_eq!(html.matches("<blockquote").count(), 2, "{html}");
    }
}
