//! Mails that were written before the wording of 25.12.2026 (#11989) and
//! never used for it: two more accounts with other folders. Measured only
//! with the argument `fresh`. Whoever words the prompt after these mails
//! needs new ones.

use crate::{Case, NONE};

/// A photographer.
pub const PHOTO_FOLDERS: [&str; 10] = [
    "Archiv",
    "Aufträge",
    "Aufträge / Hochzeit Lindner",
    "Aufträge / Stadtwerke Holm",
    "Buchhaltung",
    "Freunde",
    "Konto",
    "Reisen",
    "Steuer",
    "Versicherungen",
];

pub const PHOTO: [Case; 15] = [
    Case {
        name: "application, internship",
        right: &[NONE],
        from: ("Emre Aksoy", "emre.aksoy@post.example"),
        subject: "Praktikum im Sommer",
        text: "Guten Tag,\n\nich besuche die 10. Klasse und suche für Juni einen Praktikumsplatz bei einem Fotografen. Meinen Lebenslauf habe ich angehängt. Über eine Zusage würde ich mich sehr freuen.\n\nEmre Aksoy",
    },
    Case {
        name: "application, freelancer",
        right: &[NONE],
        from: ("Svenja Thoms", "kontakt@svenja-thoms.example"),
        subject: "Zweite Fotografin gesucht?",
        text: "Hallo,\n\nich arbeite seit vier Jahren als Fotografin und würde gern in Ihrem Team mitarbeiten. Mein Portfolio und meine Zeugnisse finden Sie im Anhang. Darf ich mich persönlich vorstellen?\n\nSvenja Thoms",
    },
    Case {
        name: "bank statement",
        right: &["Konto"],
        from: ("Volksbank Holm", "ebanking@volksbank-holm.example"),
        subject: "Kontoauszug 12/2026 verfügbar",
        text: "Sehr geehrter Kunde,\n\nder Auszug Nr. 12 zu Ihrem Geschäftskonto steht im Online-Banking zum Abruf bereit.\n\nIhre Volksbank",
    },
    Case {
        name: "bank, new fees",
        right: &["Konto"],
        from: ("Volksbank Holm", "ebanking@volksbank-holm.example"),
        subject: "Änderung unserer Kontoführungsgebühren",
        text: "Sehr geehrter Kunde,\n\nab dem 1. März kostet die Führung Ihres Geschäftskontos 9,90 € im Monat. Bitte stimmen Sie der Änderung im Online-Banking zu.",
    },
    Case {
        name: "parcel, delivered",
        right: &[NONE],
        from: ("Blitzversand", "noreply@blitzversand.example"),
        subject: "Zugestellt: Ihre Sendung 7781-22",
        text: "Hallo,\n\nwir haben Ihre Sendung heute um 11:42 Uhr bei Ihrem Nachbarn Schröder abgegeben.\n\nIhr Blitzversand",
    },
    Case {
        name: "parcel, shop dispatch",
        right: &[NONE],
        from: ("Fotobedarf Lange", "versand@fotobedarf-lange.example"),
        subject: "Ihre Bestellung ist unterwegs",
        text: "Guten Tag,\n\nwir haben das Stativ und zwei Akkus heute verschickt. Mit der Nummer 55810 können Sie das Paket verfolgen.",
    },
    Case {
        name: "newsletter, camera",
        right: &[NONE],
        from: ("Objektiv Magazin", "post@objektiv-magazin.example"),
        subject: "Zehn Ideen für Hochzeitsfotos",
        text: "Liebe Leser,\n\ndiese Woche: Licht in der Kirche, Gruppenbilder ohne Stress und unser großer Akkutest.\n\nWeiterlesen | Abmelden",
    },
    Case {
        name: "stranger sells accounting",
        right: &[NONE],
        from: ("Marco Pohl", "m.pohl@belegfix.example"),
        subject: "Nie wieder Zettelwirtschaft",
        text: "Hallo,\n\nviele Fotografen sparen mit Belegfix jede Woche einen halben Tag Buchhaltung. Wann passt Ihnen ein kurzer Anruf?\n\nMarco Pohl",
    },
    Case {
        name: "customer, wedding",
        right: &["Aufträge / Hochzeit Lindner"],
        from: ("Pia Lindner", "pia.lindner@post.example"),
        subject: "Auswahl fürs Album",
        text: "Hallo,\n\nwir haben uns für 60 Bilder von unserer Hochzeit entschieden, die Liste hängt an. Wann ist das Album fertig?\n\nLiebe Grüße\nPia und Jan Lindner",
    },
    Case {
        name: "customer, utility",
        right: &["Aufträge / Stadtwerke Holm"],
        from: ("Heike Brodersen", "h.brodersen@stadtwerke-holm.example"),
        subject: "Termin im Klärwerk",
        text: "Guten Tag,\n\ndie Aufnahmen im Klärwerk können wir am 14. Januar ab 9 Uhr machen. Bitte bringen Sie Sicherheitsschuhe mit.\n\nHeike Brodersen",
    },
    Case {
        name: "new customer, wedding",
        right: &["Aufträge"],
        from: ("Clara Ritter", "clara.ritter@post.example"),
        subject: "Hochzeit am 5. September",
        text: "Hallo,\n\nwir heiraten am 5. September und suchen noch jemanden, der uns den Tag über fotografiert. Bist du da frei, und was würde es kosten?\n\nClara und Tom",
    },
    Case {
        name: "invoice, lab",
        right: &["Buchhaltung"],
        from: ("Fotolabor Kern", "rechnung@fotolabor-kern.example"),
        subject: "Ihre Rechnung 20418",
        text: "Guten Tag,\n\nfür die Abzüge vom 9. Dezember berechnen wir 84,20 €. Die Rechnung finden Sie im Anhang, zahlbar binnen 14 Tagen.",
    },
    Case {
        name: "insurance",
        right: &["Versicherungen"],
        from: ("Nordschutz", "service@nordschutz.example"),
        subject: "Ihre Haftpflicht: neuer Beitrag",
        text: "Guten Tag,\n\nder Beitrag Ihrer Betriebshaftpflicht steigt ab Januar auf 18,40 € im Monat. Den Nachtrag zum Versicherungsschein finden Sie anbei.",
    },
    Case {
        name: "friend",
        right: &["Freunde"],
        from: ("Malte", "malte@kumpels.example"),
        subject: "Umzug",
        text: "Moin! Ich ziehe am 10. um und könnte zwei starke Arme gebrauchen. Pizza geht auf mich. Bist du dabei? Malte",
    },
    Case {
        name: "train tickets",
        right: &["Reisen"],
        from: ("Bahnreisen", "buchung@bahnreisen.example"),
        subject: "Ihre Fahrkarte nach Wien",
        text: "Vielen Dank für Ihre Buchung.\n\nHamburg – Wien, 3. Februar, Abfahrt 8:01 Uhr, Wagen 12, Platz 45. Die Fahrkarte hängt an.",
    },
];

/// A joinery with staff: folders of its own for applications and orders.
pub const JOINERY_FOLDERS: [&str; 11] = [
    "Bank",
    "Bestellungen",
    "Bewerbungen",
    "Intern",
    "Kunden",
    "Kunden / Autohaus Reimers",
    "Lieferanten",
    "Lieferanten / Holz Petri",
    "Rechnungen",
    "Verträge",
    "Werbung",
];

pub const JOINERY: [Case; 13] = [
    Case {
        name: "application with a folder",
        right: &["Bewerbungen"],
        from: ("Nils Ehlers", "nils.ehlers@post.example"),
        subject: "Bewerbung als Geselle",
        text: "Sehr geehrte Damen und Herren,\n\nnach drei Jahren bei der Tischlerei Kock möchte ich mich verändern und bewerbe mich bei Ihnen als Geselle. Meine Unterlagen liegen bei.\n\nNils Ehlers",
    },
    Case {
        name: "applicant asks again",
        right: &["Bewerbungen"],
        from: ("Aylin Kurt", "aylin.kurt@post.example"),
        subject: "Nachfrage",
        text: "Guten Tag,\n\nvor zwei Wochen habe ich Ihnen meinen Lebenslauf für die Ausbildungsstelle geschickt. Gibt es schon eine Entscheidung?\n\nAylin Kurt",
    },
    Case {
        name: "bank statement",
        right: &["Bank"],
        from: ("Förde Sparbank", "postfach@foerde-sparbank.example"),
        subject: "Ihr Auszug ist da",
        text: "Guten Tag,\n\nin Ihrem elektronischen Postfach liegt ein neuer Kontoauszug mit 34 Buchungen.",
    },
    Case {
        name: "bank, card",
        right: &["Bank"],
        from: ("Förde Sparbank", "postfach@foerde-sparbank.example"),
        subject: "Ihre neue Firmenkarte",
        text: "Guten Tag,\n\nIhre Firmenkarte läuft im Februar ab. Die neue Karte schicken wir Ihnen Mitte Januar zu, die PIN bleibt gleich.",
    },
    Case {
        name: "order on its way",
        right: &["Bestellungen"],
        from: ("Beschlag24", "versand@beschlag24.example"),
        subject: "Versandbestätigung zu Bestellung 90017",
        text: "Hallo,\n\nIhre Bestellung 90017 (40 Scharniere, 12 Griffe) hat unser Lager verlassen und kommt voraussichtlich am Mittwoch an.",
    },
    Case {
        name: "login from a new device",
        right: &[NONE],
        from: ("Planportal", "sicherheit@planportal.example"),
        subject: "Neue Anmeldung bei Ihrem Konto",
        text: "Wir haben eine Anmeldung von einem neuen Gerät festgestellt. Waren Sie das, müssen Sie nichts tun.",
    },
    Case {
        name: "advertising with a folder",
        right: &["Werbung"],
        from: ("Maschinen Voss", "aktion@maschinen-voss.example"),
        subject: "Winteraktion: Bandsägen bis 30 % günstiger",
        text: "Nur bis Ende Januar: Bandsägen, Hobel und Absauganlagen zum Aktionspreis. Kostenlose Lieferung ab 500 €.\n\nVom Verteiler abmelden",
    },
    Case {
        name: "customer, car dealer",
        right: &["Kunden / Autohaus Reimers"],
        from: ("Kai Reimers", "kai@autohaus-reimers.example"),
        subject: "Empfangstresen",
        text: "Moin,\n\nder Tresen sieht super aus, nur die linke Schublade klemmt. Könnt ihr die Tage jemanden vorbeischicken?\n\nKai Reimers",
    },
    Case {
        name: "new customer, stairs",
        right: &["Kunden"],
        from: ("Gudrun Behn", "gudrun.behn@post.example"),
        subject: "Treppe erneuern",
        text: "Guten Tag,\n\nunsere Holztreppe knarrt und zwei Stufen sind gerissen. Könnten Sie sich das ansehen und uns einen Preis nennen?\n\nGudrun Behn",
    },
    Case {
        name: "supplier with a folder",
        right: &["Lieferanten / Holz Petri"],
        from: ("Uwe Petri", "u.petri@holz-petri.example"),
        subject: "Eiche erst im Februar",
        text: "Hallo,\n\ndie Eichenbohlen, die ihr haben wolltet, bekomme ich leider erst Anfang Februar rein. Esche hätte ich sofort da.\n\nUwe Petri",
    },
    Case {
        name: "invoice, electricity",
        right: &["Rechnungen"],
        from: ("Nordstrom", "rechnung@nordstrom.example"),
        subject: "Abrechnung Ihres Stromverbrauchs",
        text: "Guten Tag,\n\nIhre Jahresrechnung liegt bei. Es ergibt sich eine Nachzahlung von 214,77 €, die wir am 15. Januar abbuchen.",
    },
    Case {
        name: "contract, van",
        right: &["Verträge"],
        from: ("Leasing Nord", "vertrag@leasing-nord.example"),
        subject: "Leasingvertrag Transporter",
        text: "Guten Tag,\n\nanbei der Leasingvertrag für den Transporter über 48 Monate. Bitte schicken Sie ihn uns unterschrieben zurück.",
    },
    Case {
        name: "colleague, holidays",
        right: &["Intern"],
        from: ("Britta (Büro)", "britta@tischlerei-ohm.example"),
        subject: "Urlaubsplan 2027",
        text: "Hallo zusammen,\n\ntragt bitte bis Freitag eure Urlaubswünsche in den Plan am Schwarzen Brett ein. Im August können höchstens zwei gleichzeitig weg.\n\nBritta",
    },
];
