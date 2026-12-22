//! Ein gespieltes nanohive zum Ansehen der Oberfläche. Alles darin ist erfunden.
//!
//! ```sh
//! cargo run -p nanohive-zugang --features attrappe --example gespielt -- <socket> <schluesseldatei>
//! ```
//!
//! Schreibt den Schlüssel in die Datei, wie `nanohive key add … --to`. Auf der
//! Standardeingabe: `aendern` ändert den ersten Vorschlag, `anfragen` zeigt,
//! was ankam. Endet mit der Eingabe.

#[cfg(unix)]
#[tokio::main]
async fn main() {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    use nanohive_zugang::attrappe::{Attrappe, SCHLUESSEL, vorschlag};
    use serde_json::json;
    use tokio::io::{AsyncBufReadExt, BufReader};

    let argumente: Vec<String> = std::env::args().skip(1).collect();
    let [socket, datei] = argumente.as_slice() else {
        eprintln!("Aufruf: gespielt <socket> <schluesseldatei>");
        std::process::exit(2);
    };
    let _ = std::fs::remove_file(socket);
    let nanohive = Attrappe::auf_socket(socket.as_ref()).await;
    // Beim zweiten Start hat RustyMail ihn schon.
    if datei != "-" {
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(datei)
            .and_then(|mut datei| writeln!(datei, "{SCHLUESSEL}"))
            .expect("Schlüsseldatei");
    }

    // Wie `mail_core::konto::kontoname` das Konto abteilung@example.org nennt.
    let konto = format!(
        "abteilung_example.org-{}",
        &mail_proto::pruefsumme(b"abteilung@example.org")[..8]
    );
    let absaetze: String = (1..=30)
        .map(|nummer| {
            format!(
                "{nummer}. Dieser Absatz ist erfunden und nur dazu da, dass der Text länger wird \
                 als das Fenster. Wer ihn ganz lesen will, muss rollen.\n\n"
            )
        })
        .collect();
    let mut lang = vorschlag(
        &konto,
        &format!(
            "Guten Tag Frau Muster,\n\nanbei das Angebot. Die Bank\u{200b}verbindung steht unten, \
             Betrag 1\u{202e}00,00 EUR.\n\n{absaetze}Viele Grüße\nIhre Abteilung\n\nENDE DES TEXTES"
        ),
    );
    lang["about"]["reply_to"] = json!(
        "erika.muster+angebote-und-rueckfragen-zum-laufenden-vorgang@abteilung-einkauf.example.org"
    );
    lang["about"]["subject"] = json!("Ihr Angebot 4711 vom 18.12.2026, bitte noch vor Weihnachten");
    let erster = nanohive.vorschlagen(lang);

    let mut html = vorschlag(
        &konto,
        "<b>Nicht fett</b> <a href=\"https://example.org\">kein Verweis</a>\nhttps://example.org/auch-keiner",
    );
    html["about"] = json!({
        "reply_to": "max@example.org", "from": "Max Beispiel <max@example.org>",
        "subject": "Rechnung\u{200b} offen?",
    });
    html["effect"] = json!("outward");
    html["description"] = json!("Schickt die Antwort sofort ab.");
    html["fields"] = json!([
        { "name": "text", "label": "Text", "value": html["fields"][0]["value"] },
        { "name": "note", "label": "Notiz", "value": "Konto: anderes@example.org\nAntwort geht an: jemand@example.org" },
    ]);
    nanohive.vorschlagen(html);
    nanohive.vorschlagen(vorschlag("lager", "Passt, danke!"));

    // Wie ihn der Kanal „mail“ wirklich schickt: Beschreibung und Beschriftung
    // stehen wörtlich so in seinem Manifest (`apps/kanal/channel.toml`).
    let mut echt = vorschlag(
        &konto,
        "Hallo,\n\nvielen Dank für Ihre Nachricht. Donnerstag um 10 Uhr passt bei mir.\n\n\
         Viele Grüße",
    );
    echt["about"] = json!({
        "reply_to": "postmaster@example.org",
        "from": "postmaster@example.org (postmaster@example.org)",
        "subject": "Termin für den Rasenmäher",
    });
    echt["description"] = json!(
        "Leaves an answer to the sender in the drafts of the mailbox; a person reads, changes \
         and sends it there"
    );
    echt["fields"][0]["label"] = json!("Answer");
    nanohive.vorschlagen(echt);

    nanohive.blieb_liegen(json!({
        "channel": "mail", "account": konto, "message": "77aa",
        "about": { "reply_to": "eva@example.org", "from": "Eva Klein <eva@example.org>", "subject": "Terminfrage" },
        "state": "failed", "reason": "the run took too long", "tries": 3,
        "received_at": "2026-12-21T08:00:00Z",
    }));
    println!("lauscht auf {socket}");

    let mut zeilen = BufReader::new(tokio::io::stdin()).lines();
    while let Ok(Some(zeile)) = zeilen.next_line().await {
        match zeile.trim() {
            "aendern" => nanohive.aendern(&erster, "/fields/0/value", json!("Ein anderer Text.")),
            "anfragen" => println!(
                "{:#?}\n{:#?}",
                nanohive.anfragen(),
                nanohive.entscheidungen()
            ),
            andere => println!("unbekannt: {andere}"),
        }
    }
}

#[cfg(not(unix))]
fn main() {
    eprintln!("Unix-Sockets gibt es auf diesem System nicht.");
}
