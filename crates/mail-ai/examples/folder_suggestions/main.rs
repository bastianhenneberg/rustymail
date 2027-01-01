//! How often the folder suggestion is right, against a real Ollama — not in
//! `cargo test`, only by hand:
//!
//! ```sh
//! cargo run -p mail-ai --example folder_suggestions -- http://127.0.0.1:11434 qwen3:8b 10
//! ```
//!
//! Asks for every made-up mail as often as the last argument says, through
//! the same source and prompt as the app. Whoever changes
//! `prompts/folder.txt` or the kinds of mail runs it before and after. All
//! mails here and in `more.rs` have guided the wording. Those in `fresh.rs`
//! have not: they are asked only with `fresh` as a fourth argument, once the
//! wording stands.
//! `years` asks the first mails again in an account with an archive by year.
//! The first request may make Ollama load the model.

use std::collections::BTreeMap;

use mail_ai::{Ollama, Source};
use mail_assistant::{Action, MailContent, Message, YearArchive};

mod fresh;
mod more;

const FOLDERS: [&str; 12] = [
    "Archiv",
    "Bank",
    "Behörden",
    "Kunden",
    "Kunden / Müller Bau",
    "Kunden / Tischlerei Brandt",
    "Privat",
    "Privat / Urlaub",
    "Projekte",
    "Projekte / Webshop",
    "Rechnungen",
    "Verträge",
];

/// [`FOLDERS`] with an archive by year: a folder that fits still has to win,
/// and mail for none of them is to stay that (#12012).
const YEAR_FOLDERS: [&str; 15] = [
    "Archiv",
    "Archiv / 2024",
    "Archiv / 2025",
    "Archiv / 2026",
    "Bank",
    "Behörden",
    "Kunden",
    "Kunden / Müller Bau",
    "Kunden / Tischlerei Brandt",
    "Privat",
    "Privat / Urlaub",
    "Projekte",
    "Projekte / Webshop",
    "Rechnungen",
    "Verträge",
];

/// Another account, for `OTHER`: other names, a folder for newsletters.
const OTHER_FOLDERS: [&str; 9] = [
    "Familie",
    "Finanzen",
    "Finanzen / Steuer",
    "Mandanten",
    "Mandanten / Hansen",
    "Mandanten / Yilmaz GmbH",
    "Newsletter",
    "Verein",
    "Wohnung",
];

/// The answer when no folder fits.
const NONE: &str = "-";

struct Case {
    name: &'static str,
    /// Every folder a human would accept; [`NONE`] for "none fits".
    right: &'static [&'static str],
    from: (&'static str, &'static str),
    subject: &'static str,
    text: &'static str,
}

const TUNING: [Case; 16] = [
    Case {
        name: "newsletter, tools",
        right: &[NONE],
        from: ("Werkzeug Weber", "newsletter@werkzeug-weber.example"),
        subject: "Nur diese Woche: 20 % auf alle Akkuschrauber",
        text: "Liebe Kundin, lieber Kunde,\n\nder Winter ist Werkstattzeit! Sichern Sie sich bis Sonntag 20 % auf alle Akkuschrauber und Bohrhämmer.\n\nJetzt im Shop stöbern.\n\nSie erhalten diese E-Mail, weil Sie sich für unseren Newsletter angemeldet haben. Hier abmelden.",
    },
    Case {
        name: "newsletter, trade press",
        right: &[NONE],
        from: ("Handwerk Heute", "redaktion@handwerk-heute.example"),
        subject: "Ihr Wochenüberblick: Fachkräfte, Förderung, Digitalisierung",
        text: "Guten Morgen,\n\ndas waren die Themen der Woche:\n- So gewinnen Betriebe neue Kunden\n- Neue Förderung für Wärmepumpen\n- Fünf Tipps für bessere Angebote\n\nAlle Artikel lesen Sie auf unserer Webseite.\n\nNewsletter abbestellen",
    },
    Case {
        name: "newsletter, software",
        right: &[NONE],
        from: ("Planwerk", "news@planwerk.example"),
        subject: "Neu im Dezember: Projekte schneller planen",
        text: "Hallo,\n\nmit der neuen Zeitleiste planen Sie Ihre Projekte noch schneller. Außerdem neu: Vorlagen für Webshops und ein Kundenportal.\n\nJetzt ausprobieren!\n\nDas Planwerk-Team\nAbmelden | Impressum",
    },
    Case {
        name: "newsletter, travel",
        right: &[NONE],
        from: ("Reisewelt", "angebote@reisewelt.example"),
        subject: "Last Minute: Mallorca ab 299 €",
        text: "Raus aus dem Grau! Unsere Top-Angebote für Januar:\n\nMallorca, 7 Tage ab 299 €\nKreta, 7 Tage ab 389 €\n\nNur solange der Vorrat reicht. Vom Newsletter abmelden.",
    },
    Case {
        name: "login code",
        right: &[NONE],
        from: ("Cloudablage", "noreply@cloudablage.example"),
        subject: "Ihr Anmeldecode",
        text: "Ihr Code lautet 482 113. Er gilt 10 Minuten. Wenn Sie sich nicht angemeldet haben, ändern Sie bitte Ihr Passwort.",
    },
    Case {
        name: "cold sales mail",
        right: &[NONE],
        from: ("Tim Vogt", "tim.vogt@rankingprofis.example"),
        subject: "Mehr Kunden über Google?",
        text: "Hallo,\n\nich habe mir Ihre Webseite angesehen und sofort drei Punkte gefunden, mit denen Sie mehr Kunden gewinnen. Haben Sie diese Woche 15 Minuten für ein kurzes Gespräch?\n\nViele Grüße\nTim Vogt",
    },
    Case {
        name: "parcel notice",
        right: &[NONE],
        from: ("Paketdienst Nord", "sendung@paketdienst-nord.example"),
        subject: "Ihr Paket kommt morgen",
        text: "Ihre Sendung 0034 0434 1612 kommt morgen zwischen 10 und 13 Uhr. Sie können einen Ablageort angeben.",
    },
    Case {
        name: "invoice, hosting",
        right: &["Rechnungen"],
        from: ("Serverhaus GmbH", "buchhaltung@serverhaus.example"),
        subject: "Rechnung R-2026-11873",
        text: "Guten Tag,\n\nanbei erhalten Sie die Rechnung R-2026-11873 über 47,60 € für Dezember. Der Betrag wird am 3. Januar abgebucht.\n\nMit freundlichen Grüßen\nServerhaus GmbH",
    },
    Case {
        name: "reminder of payment",
        right: &["Rechnungen"],
        from: ("Papier Lorenz", "mahnwesen@papier-lorenz.example"),
        subject: "Zahlungserinnerung zu Rechnung 5521",
        text: "Sehr geehrte Damen und Herren,\n\nzu unserer Rechnung 5521 über 112,30 € konnten wir noch keinen Zahlungseingang feststellen. Bitte überweisen Sie bis zum 5. Januar.",
    },
    Case {
        name: "customer, own folder",
        right: &["Kunden / Müller Bau"],
        from: ("Sabine Müller", "s.mueller@mueller-bau.example"),
        subject: "Änderung am Angebot",
        text: "Hallo,\n\nwir hätten im Angebot gern noch die zweite Treppe dabei. Können Sie uns das bis Donnerstag schicken?\n\nViele Grüße\nSabine Müller\nMüller Bau GmbH",
    },
    Case {
        name: "new customer asks",
        right: &["Kunden"],
        from: ("Jonas Peters", "jonas.peters@praxis-peters.example"),
        subject: "Anfrage neue Webseite",
        text: "Guten Tag,\n\nich eröffne im März eine Praxis für Physiotherapie und suche jemanden, der mir die Webseite baut. Was würde das ungefähr kosten, und wann hätten Sie Zeit?\n\nFreundliche Grüße\nJonas Peters",
    },
    Case {
        name: "private, birthday",
        right: &["Privat"],
        from: ("Oma Inge", "inge@familie.example"),
        subject: "Geburtstag",
        text: "Mein Lieber,\n\nkommst du am Sonntag zum Kaffee? Tante Gerda bringt Kuchen mit. Ich freue mich auf euch alle!\n\nDeine Oma",
    },
    Case {
        name: "private, booked trip",
        right: &["Privat / Urlaub"],
        from: ("Pension Seeblick", "info@pension-seeblick.example"),
        subject: "Ihre Buchung vom 12. bis 19. Juli",
        text: "Guten Tag,\n\nwir bestätigen Ihre Buchung: Doppelzimmer mit Frühstück vom 12. bis 19. Juli für zwei Erwachsene und ein Kind. Wir freuen uns auf Ihren Urlaub bei uns.",
    },
    Case {
        name: "bank statement",
        right: &["Bank"],
        from: ("Sparbank Kiel", "service@sparbank-kiel.example"),
        subject: "Neuer Kontoauszug im Postfach",
        text: "Guten Tag,\n\nIhr Kontoauszug für Dezember liegt in Ihrem Online-Postfach bereit.",
    },
    Case {
        name: "tax office",
        right: &["Behörden"],
        from: ("Finanzamt Kiel", "poststelle@finanzamt-kiel.example"),
        subject: "Ihre Umsatzsteuer-Voranmeldung",
        text: "Sehr geehrte Damen und Herren,\n\nfür den Zeitraum November liegt uns noch keine Voranmeldung vor. Bitte reichen Sie sie umgehend nach.",
    },
    Case {
        name: "project, webshop",
        right: &["Projekte / Webshop"],
        from: ("Lena Koch", "lena@koch-gestaltung.example"),
        subject: "Webshop: Entwurf der Kasse",
        text: "Hi,\n\nanbei der neue Entwurf für die Kasse im Webshop. Die Versandarten stehen jetzt vor der Zahlung. Schaust du bis morgen drüber?\n\nLena",
    },
];

const CHECK: [Case; 10] = [
    Case {
        name: "newsletter, wine",
        right: &[NONE],
        from: ("Weinkontor Süd", "post@weinkontor-sued.example"),
        subject: "Unsere Festtagsweine sind da",
        text: "Liebe Weinfreunde,\n\nsechs Flaschen zum Preis von fünf, dazu ein Rezept für Rehrücken. Bestellen Sie bis zum 20. Dezember, dann ist alles rechtzeitig da.\n\nKeine Post mehr? Hier austragen.",
    },
    Case {
        name: "newsletter, bank topics, English",
        right: &[NONE],
        from: ("Money Matters", "hello@moneymatters.example"),
        subject: "5 banking trends you should know",
        text: "Hi there,\n\nthis week: why banks bet on instant payments, how to read your contracts, and a podcast about invoices.\n\nUnsubscribe at any time.",
    },
    Case {
        name: "social network notice",
        right: &[NONE],
        from: ("Netzwerk Beruf", "mitteilung@netzwerk-beruf.example"),
        subject: "Sie haben 3 neue Kontaktanfragen",
        text: "Paul Sommer und zwei weitere Personen möchten sich mit Ihnen vernetzen. Jetzt ansehen.",
    },
    Case {
        name: "webinar invitation",
        right: &[NONE],
        from: ("Akademie Digital", "einladung@akademie-digital.example"),
        subject: "Kostenloses Webinar: Verträge richtig gestalten",
        text: "Am 14. Januar zeigen unsere Experten, worauf es bei Verträgen ankommt. Melden Sie sich jetzt kostenlos an, die Plätze sind begrenzt.",
    },
    Case {
        name: "survey",
        right: &[NONE],
        from: ("Hotelportal", "feedback@hotelportal.example"),
        subject: "Wie zufrieden sind Sie mit uns?",
        text: "Ihre Meinung zählt! Nehmen Sie an unserer Umfrage teil und gewinnen Sie einen von zehn Gutscheinen.",
    },
    Case {
        name: "invoice, phone, English",
        right: &["Rechnungen"],
        from: ("Telco", "billing@telco.example"),
        subject: "Your invoice for December",
        text: "Hello,\n\nplease find attached your invoice no. 88213 for 29.99 EUR. It is due on 8 January.",
    },
    Case {
        name: "customer complains",
        right: &["Kunden / Tischlerei Brandt"],
        from: ("Ole Brandt", "ole@tischlerei-brandt.example"),
        subject: "Kontaktformular geht nicht",
        text: "Moin,\n\nseit gestern kommen über das Kontaktformular auf unserer Seite keine Anfragen mehr an. Kannst du bitte nachsehen?\n\nGruß\nOle Brandt",
    },
    Case {
        name: "contract to sign",
        right: &["Verträge"],
        from: ("Hausverwaltung Nord", "verwaltung@hv-nord.example"),
        subject: "Mietvertrag Büro Hafenstraße",
        text: "Guten Tag,\n\nanbei der Mietvertrag für das Büro in der Hafenstraße 4. Bitte senden Sie uns ein unterschriebenes Exemplar zurück.",
    },
    Case {
        name: "new customer asks, short",
        right: &["Kunden"],
        from: ("Miriam Adler", "adler@blumen-adler.example"),
        subject: "Frage",
        text: "Hallo, ein Bekannter hat Sie empfohlen. Machen Sie auch Logos? Ich habe einen Blumenladen und bräuchte eins. Was kostet so etwas bei Ihnen? Danke, Miriam Adler",
    },
    Case {
        name: "private, friend",
        right: &["Privat"],
        from: ("Karsten", "karsten@freunde.example"),
        subject: "Samstag",
        text: "Na du, Samstag Kneipe wie immer? Bringe die Fotos vom Grillen mit. Bis dann, Karsten",
    },
];

const OTHER: [Case; 10] = [
    Case {
        name: "newsletter with its own folder",
        right: &["Newsletter"],
        from: ("Gartenfreund", "newsletter@gartenfreund.example"),
        subject: "Was jetzt im Garten zu tun ist",
        text: "Liebe Leserinnen und Leser,\n\nim Dezember brauchen Rosen Schutz vor Frost. Dazu: die besten Vogelhäuser im Test.\n\nNewsletter abbestellen",
    },
    Case {
        name: "new client asks",
        right: &["Mandanten"],
        from: ("Rolf Petersen", "rolf.petersen@post.example"),
        subject: "Kündigung erhalten",
        text: "Sehr geehrte Frau Rechtsanwältin,\n\nmein Arbeitgeber hat mir gekündigt. Können Sie mich vertreten? Ich brauche schnell einen Termin.\n\nRolf Petersen",
    },
    Case {
        name: "client with a folder",
        right: &["Mandanten / Yilmaz GmbH"],
        from: ("Deniz Yilmaz", "deniz@yilmaz-gmbh.example"),
        subject: "Unterlagen zum Verfahren",
        text: "Guten Tag,\n\nanbei die Unterlagen, um die Sie gebeten hatten. Reicht das für die Klageerwiderung?\n\nDeniz Yilmaz",
    },
    Case {
        name: "tax adviser",
        right: &["Finanzen / Steuer"],
        from: ("Steuerbüro Claasen", "kanzlei@stb-claasen.example"),
        subject: "Belege für die Steuererklärung 2025",
        text: "Guten Tag,\n\nfür Ihre Steuererklärung fehlen uns noch die Spendenbelege. Bitte schicken Sie sie bis Mitte Januar.",
    },
    Case {
        name: "landlord",
        right: &["Wohnung"],
        from: ("Hausmeister Kruse", "kruse@hausservice.example"),
        subject: "Heizung im 2. Stock",
        text: "Hallo,\n\nam Dienstag kommt der Monteur wegen der Heizung in Ihrer Wohnung. Sind Sie zwischen 8 und 10 Uhr da?",
    },
    Case {
        name: "sister",
        right: &["Familie"],
        from: ("Anke", "anke@zuhause.example"),
        subject: "Mamas Geschenk",
        text: "Hey,\n\nlegen wir für Mama zusammen? Ich dachte an den Sessel. Sag kurz Bescheid.\n\nKuss, Anke",
    },
    Case {
        name: "sports club",
        right: &["Verein"],
        from: ("TSV Nordufer", "vorstand@tsv-nordufer.example"),
        subject: "Einladung zur Mitgliederversammlung",
        text: "Liebe Mitglieder,\n\nam 20. Januar um 19 Uhr treffen wir uns im Vereinsheim zur Mitgliederversammlung. Auf der Tagesordnung steht die Wahl des Vorstands.",
    },
    Case {
        name: "password changed",
        right: &[NONE],
        from: ("Streamfunk", "konto@streamfunk.example"),
        subject: "Ihr Passwort wurde geändert",
        text: "Hallo,\n\ndas Passwort für Ihr Konto wurde gerade geändert. Waren Sie das nicht? Dann melden Sie sich bei unserem Support.",
    },
    Case {
        name: "stranger sells software",
        right: &[NONE],
        from: ("Nina Falk", "falk@kanzleisoft.example"),
        subject: "Mandanten schneller betreuen",
        text: "Guten Tag,\n\nmit KanzleiSoft sparen Sie zwei Stunden am Tag. Darf ich Ihnen das Programm nächste Woche zeigen?\n\nNina Falk, Vertrieb",
    },
    Case {
        name: "job application",
        right: &[NONE],
        from: ("Lea Winter", "lea.winter@post.example"),
        subject: "Bewerbung als Auszubildende",
        text: "Sehr geehrte Damen und Herren,\n\nich bewerbe mich um einen Ausbildungsplatz ab August. Lebenslauf und Zeugnisse hängen an.\n\nLea Winter",
    },
];

/// More of the kinds #11989 is about: applications, bank statements, parcels.
/// They guided the wording.
const VARIANTS: [Case; 6] = [
    Case {
        name: "application, driver",
        right: &[NONE],
        from: ("Holger Matz", "holger.matz@post.example"),
        subject: "Initiativbewerbung",
        text: "Sehr geehrte Damen und Herren,\n\nich suche ab Februar eine neue Stelle als Fahrer und Lagerhelfer. Führerschein und Zeugnisse finden Sie im Anhang. Ich freue mich auf Ihre Einladung.\n\nHolger Matz",
    },
    Case {
        name: "application, web developer",
        right: &[NONE],
        from: ("Yara Simon", "yara.simon@post.example"),
        subject: "Stelle als Webentwicklerin",
        text: "Guten Tag,\n\nIhre Webshop-Projekte gefallen mir sehr. Haben Sie eine Stelle frei? Meinen Lebenslauf schicke ich gern zu.\n\nYara Simon",
    },
    Case {
        name: "statement, credit card",
        right: &["Bank"],
        from: ("Kartenservice Union", "service@kartenservice-union.example"),
        subject: "Ihre Kreditkartenabrechnung",
        text: "Guten Tag,\n\ndie Umsätze Ihrer Kreditkarte für November können Sie jetzt online ansehen. Der Saldo von 312,08 € wird von Ihrem Girokonto eingezogen.",
    },
    Case {
        name: "statement, savings",
        right: &["Bank"],
        from: ("Sparbank Kiel", "service@sparbank-kiel.example"),
        subject: "Jahresauszug Tagesgeld",
        text: "Guten Tag,\n\nanbei der Jahresauszug zu Ihrem Tagesgeldkonto mit den Zinsen für 2026.",
    },
    Case {
        name: "parcel at the shop",
        right: &[NONE],
        from: ("Paketdienst Nord", "sendung@paketdienst-nord.example"),
        subject: "Ihr Paket liegt zur Abholung bereit",
        text: "Wir haben Sie nicht angetroffen. Ihr Paket liegt bis zum 4. Januar im Kiosk Hafenstraße 12 bereit. Bitte bringen Sie Ihren Ausweis mit.",
    },
    Case {
        name: "parcel, English",
        right: &[NONE],
        from: ("ShipFast", "tracking@shipfast.example"),
        subject: "Your package is out for delivery",
        text: "Good news! Your package 99-1207 is out for delivery and will arrive today before 6 pm.",
    },
];

/// The same for [`OTHER_FOLDERS`].
const OTHER_VARIANTS: [Case; 4] = [
    Case {
        name: "application, office",
        right: &[NONE],
        from: ("Rieke Jansen", "rieke.jansen@post.example"),
        subject: "Bewerbung Sekretariat",
        text: "Sehr geehrte Damen und Herren,\n\nmit großem Interesse habe ich Ihre Anzeige gelesen. Ich bin gelernte Rechtsanwaltsfachangestellte und bewerbe mich auf die Stelle im Sekretariat.\n\nRieke Jansen",
    },
    Case {
        name: "application, trainee lawyer",
        right: &[NONE],
        from: ("Tobias Reuter", "tobias.reuter@post.example"),
        subject: "Referendariat ab Mai",
        text: "Sehr geehrte Frau Kollegin,\n\nich möchte meine Anwaltsstation gern in Ihrer Kanzlei machen. Lebenslauf und Examenszeugnis füge ich bei.\n\nTobias Reuter",
    },
    Case {
        name: "bank statement",
        right: &["Finanzen"],
        from: ("Hansebank", "info@hansebank.example"),
        subject: "Ihr Kontoauszug",
        text: "Guten Tag,\n\nIhr Kontoauszug für Dezember steht im Online-Banking bereit.",
    },
    Case {
        name: "parcel notice",
        right: &[NONE],
        from: ("Paketdienst Nord", "sendung@paketdienst-nord.example"),
        subject: "Zustellung heute",
        text: "Ihr Paket von Schuhhaus Lars kommt heute zwischen 14 und 16 Uhr.",
    },
];

/// 25.12.2026, for every mail.
const DATE_MS: i64 = 1_798_207_380_000;

fn mail(case: &Case) -> MailContent {
    MailContent {
        messages: vec![Message {
            sender_name: Some(case.from.0.into()),
            sender_address: case.from.1.into(),
            date_ms: DATE_MS,
            subject: case.subject.into(),
            text: case.text.into(),
            quoted: String::new(),
            from_me: false,
            attachments: vec![],
        }],
    }
}

/// Hits and requests, for mails with a folder and for those without.
#[derive(Default)]
struct Tally {
    folder: (usize, usize),
    none: (usize, usize),
}

async fn measure(title: &str, cases: &[Case], folders: &[&str], source: &Ollama, rounds: usize) {
    let folder: Vec<String> = folders.iter().map(|name| (*name).to_owned()).collect();
    let action = Action::Folder {
        archive: YearArchive::find(
            &["Archiv".into()],
            &folder,
            mail_assistant::utc_year(DATE_MS),
        ),
        folder,
    };
    let mut tally = Tally::default();
    println!("\n| {title} | right | hits | answers |\n|---|---|---|---|");
    for case in cases {
        let mail = mail(case);
        let mut answers: BTreeMap<String, usize> = BTreeMap::new();
        for _ in 0..rounds {
            let answer = match source.run(&action, &mail).await {
                Ok(suggestion) => suggestion.folder.unwrap_or_else(|| NONE.into()),
                Err(error) => format!("ERROR {error}"),
            };
            *answers.entry(answer).or_default() += 1;
        }
        let hits: usize = case
            .right
            .iter()
            .filter_map(|right| answers.get(*right))
            .sum();
        let sum = if case.right == [NONE] {
            &mut tally.none
        } else {
            &mut tally.folder
        };
        sum.0 += hits;
        sum.1 += rounds;
        let answers: Vec<String> = answers
            .iter()
            .map(|(answer, count)| format!("{answer} ×{count}"))
            .collect();
        println!(
            "| {} | {} | {hits}/{rounds} | {} |",
            case.name,
            case.right.join(" or "),
            answers.join(", ")
        );
    }
    println!(
        "none fits: {}/{}, a folder fits: {}/{}",
        tally.none.0, tally.none.1, tally.folder.0, tally.folder.1
    );
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut arguments = std::env::args().skip(1);
    let (Some(address), Some(model)) = (arguments.next(), arguments.next()) else {
        eprintln!("usage: folder_suggestions <address> <model> [rounds] [fresh|years]");
        std::process::exit(2);
    };
    let rounds = arguments
        .next()
        .and_then(|rounds| rounds.parse().ok())
        .unwrap_or(10);
    let set = arguments.next();
    let fresh = set.as_deref() == Some("fresh");
    // Examples are test builds too; whoever names the address means it.
    mail_proto::test_net::allow_host(&address);
    let source = Ollama::new(&address, &model).expect("address");
    println!("{model}, {rounds} requests per mail");
    if set.as_deref() == Some("years") {
        measure("tuning, years", &TUNING, &YEAR_FOLDERS, &source, rounds).await;
        measure("check, years", &CHECK, &YEAR_FOLDERS, &source, rounds).await;
        measure("variants, years", &VARIANTS, &YEAR_FOLDERS, &source, rounds).await;
        return;
    }
    if fresh {
        measure(
            "fresh, practice",
            &fresh::PRACTICE,
            &fresh::PRACTICE_FOLDERS,
            &source,
            rounds,
        )
        .await;
        measure(
            "fresh, publisher",
            &fresh::PUBLISHER,
            &fresh::PUBLISHER_FOLDERS,
            &source,
            rounds,
        )
        .await;
        return;
    }
    measure("tuning", &TUNING, &FOLDERS, &source, rounds).await;
    measure("check", &CHECK, &FOLDERS, &source, rounds).await;
    measure("other account", &OTHER, &OTHER_FOLDERS, &source, rounds).await;
    measure("variants", &VARIANTS, &FOLDERS, &source, rounds).await;
    measure(
        "other account, variants",
        &OTHER_VARIANTS,
        &OTHER_FOLDERS,
        &source,
        rounds,
    )
    .await;
    measure(
        "photographer",
        &more::PHOTO,
        &more::PHOTO_FOLDERS,
        &source,
        rounds,
    )
    .await;
    measure(
        "joinery",
        &more::JOINERY,
        &more::JOINERY_FOLDERS,
        &source,
        rounds,
    )
    .await;
}
