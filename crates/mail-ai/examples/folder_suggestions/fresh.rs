//! Mails for the final check, written and committed before the wording they
//! check. Measured only with the argument `fresh`. Whoever words the prompt
//! after these mails needs new ones.

use crate::{Case, NONE};

/// A physiotherapist.
pub const PRACTICE_FOLDERS: [&str; 10] = [
    "Arzt",
    "Belege",
    "Kanzlei",
    "Kinder",
    "Kinder / Schule",
    "Patienten",
    "Patienten / Familie Doll",
    "Patienten / Wohnheim Aue",
    "Sparkasse",
    "Urlaub",
];

pub const PRACTICE: [Case; 15] = [
    Case {
        name: "application, physio",
        right: &[NONE],
        from: ("Lukas Hahn", "lukas.hahn@post.example"),
        subject: "Bewerbung um die ausgeschriebene Stelle",
        text: "Guten Tag,\n\nich bin seit zwei Jahren examinierter Physiotherapeut und möchte mich beruflich verändern. Meine Unterlagen habe ich angefügt.\n\nLukas Hahn",
    },
    Case {
        name: "application, holiday job",
        right: &[NONE],
        from: ("Mira Stein", "mira.stein@post.example"),
        subject: "Ferienjob?",
        text: "Hallo,\n\nich bin 17 und suche für die Osterferien eine Arbeit am Empfang. Brauchen Sie jemanden? Ich kann gern vorbeikommen.\n\nMira Stein",
    },
    Case {
        name: "parcel, customs",
        right: &[NONE],
        from: ("Eilpost", "info@eilpost.example"),
        subject: "Ihre Sendung wird verzollt",
        text: "Ihre Sendung aus der Schweiz liegt beim Zoll. Wir melden uns, sobald sie weitergeht. Voraussichtliche Zustellung: Montag.",
    },
    Case {
        name: "parcel, returned",
        right: &[NONE],
        from: ("Schuhversand Lutz", "service@schuhversand-lutz.example"),
        subject: "Ihre Rücksendung ist angekommen",
        text: "Guten Tag,\n\nwir haben die zurückgeschickten Schuhe erhalten. Ihr Geld bekommen Sie in den nächsten Tagen zurück.",
    },
    Case {
        name: "bank statement",
        right: &["Sparkasse"],
        from: ("Sparkasse Wester", "mitteilung@sparkasse-wester.example"),
        subject: "Neue Dokumente in Ihrem Postfach",
        text: "Guten Tag,\n\nin Ihrem Postfach finden Sie den Kontoauszug Dezember und eine Zinsbescheinigung.",
    },
    Case {
        name: "bank, appointment",
        right: &["Sparkasse"],
        from: (
            "Jutta Rau, Sparkasse Wester",
            "j.rau@sparkasse-wester.example",
        ),
        subject: "Ihr Kreditantrag",
        text: "Guten Tag,\n\nfür den Kredit zum Praxisumbau fehlt uns noch die Aufstellung der Kosten. Passt Ihnen ein Gespräch am 12. Januar?\n\nJutta Rau",
    },
    Case {
        name: "invoice, water",
        right: &["Belege"],
        from: ("Wasserwerk Wester", "abrechnung@wasserwerk-wester.example"),
        subject: "Jahresabrechnung Wasser",
        text: "Guten Tag,\n\nanbei die Rechnung für Ihren Wasserverbrauch. Den Betrag von 96,15 € ziehen wir am 20. Januar von Ihrem Konto ein.",
    },
    Case {
        name: "receipt, online shop",
        right: &["Belege"],
        from: ("Praxisbedarf Moll", "rechnung@praxisbedarf-moll.example"),
        subject: "Rechnung zu Ihrer Bestellung 3307",
        text: "Guten Tag,\n\nim Anhang finden Sie die Rechnung über 158,00 € für drei Gymnastikmatten. Vielen Dank für Ihren Einkauf.",
    },
    Case {
        name: "newsletter, health",
        right: &[NONE],
        from: ("Bewegung Aktuell", "info@bewegung-aktuell.example"),
        subject: "Rückenschmerzen? Diese Übungen helfen Ihren Patienten",
        text: "Liebe Leserinnen und Leser,\n\nunsere Themen im Januar: Faszien, richtig sitzen, Neues aus der Forschung.\n\nWenn Sie keine Mails mehr wünschen, klicken Sie hier.",
    },
    Case {
        name: "stranger sells website",
        right: &[NONE],
        from: ("Dana Kunze", "kunze@praxisweb.example"),
        subject: "Ihre Praxis im Internet",
        text: "Guten Tag,\n\nwir bauen Webseiten für Praxen und haben gerade noch Plätze frei. Darf ich Ihnen ein Angebot machen?\n\nDana Kunze",
    },
    Case {
        name: "patient with a folder",
        right: &["Patienten / Familie Doll"],
        from: ("Renate Doll", "renate.doll@post.example"),
        subject: "Termin am Dienstag",
        text: "Guten Tag,\n\nmein Mann kann am Dienstag leider nicht kommen. Haben Sie in der Woche danach noch etwas frei?\n\nRenate Doll",
    },
    Case {
        name: "home with a folder",
        right: &["Patienten / Wohnheim Aue"],
        from: ("Pflegeleitung Wohnheim Aue", "pflege@wohnheim-aue.example"),
        subject: "Hausbesuche im Januar",
        text: "Guten Tag,\n\nim Januar haben wir fünf Bewohner für Ihre Besuche vorgesehen. Die Liste liegt bei.",
    },
    Case {
        name: "new patient",
        right: &["Patienten"],
        from: ("Georg Timm", "georg.timm@post.example"),
        subject: "Knieoperation",
        text: "Guten Tag,\n\nich bin am Knie operiert worden und brauche ab nächster Woche Krankengymnastik. Nehmen Sie noch neue Leute auf?\n\nGeorg Timm",
    },
    Case {
        name: "school",
        right: &["Kinder / Schule"],
        from: ("Grundschule am Deich", "sekretariat@gs-deich.example"),
        subject: "Elternabend der 3b",
        text: "Liebe Eltern,\n\nder Elternabend der Klasse 3b findet am 21. Januar um 19:30 Uhr im Musikraum statt.",
    },
    Case {
        name: "holiday home",
        right: &["Urlaub"],
        from: ("Ferienhof Bergblick", "hof@bergblick.example"),
        subject: "Bestätigung Ihres Aufenthalts",
        text: "Guten Tag,\n\nwir haben die Wohnung für Sie vom 3. bis 10. April reserviert. Die Anzahlung ist eingegangen. Bis bald in den Bergen!",
    },
];

/// A publisher, folder names in two languages.
pub const PUBLISHER_FOLDERS: [&str; 12] = [
    "Ablage",
    "Anwalt",
    "Autoren",
    "Autoren / Petra Nehls",
    "Hausbank",
    "Invoices",
    "Jobs",
    "Pressemitteilungen",
    "Team",
    "Travel",
    "Verlag",
    "Verlag / Herbstprogramm",
];

pub const PUBLISHER: [Case; 13] = [
    Case {
        name: "application, folder in English",
        right: &["Jobs"],
        from: ("Farid Nazari", "farid.nazari@post.example"),
        subject: "Volontariat ab April",
        text: "Sehr geehrte Damen und Herren,\n\nich habe gerade mein Germanistikstudium abgeschlossen und bewerbe mich um ein Volontariat im Lektorat. Zeugnisse im Anhang.\n\nFarid Nazari",
    },
    Case {
        name: "application, English",
        right: &["Jobs"],
        from: ("Olivia Grant", "olivia.grant@mail.example"),
        subject: "Application: junior editor",
        text: "Dear team,\n\nI would like to apply for the position of junior editor. Please find my CV attached.\n\nKind regards,\nOlivia Grant",
    },
    Case {
        name: "bank statement",
        right: &["Hausbank"],
        from: ("Kontor Bank", "kundenservice@kontorbank.example"),
        subject: "Ihr Kontoauszug Nr. 52",
        text: "Guten Tag,\n\nder Kontoauszug Nr. 52 ist da. Sie können ihn im Online-Banking herunterladen.",
    },
    Case {
        name: "credit card",
        right: &["Hausbank"],
        from: ("Kontor Bank", "kundenservice@kontorbank.example"),
        subject: "Umsatzübersicht Ihrer Firmenkarte",
        text: "Guten Tag,\n\ndie Übersicht für November liegt bereit. Den Saldo von 418,60 € buchen wir am 2. Januar ab.",
    },
    Case {
        name: "parcel, today",
        right: &[NONE],
        from: ("Paketblitz", "status@paketblitz.example"),
        subject: "Heute kommt Ihre Lieferung",
        text: "Ihr Fahrer ist unterwegs und in etwa zwei Stunden bei Ihnen.",
    },
    Case {
        name: "invoice, printer",
        right: &["Invoices"],
        from: ("Druckhaus Sommer", "rechnung@druckhaus-sommer.example"),
        subject: "Rechnung 7741, Broschüren",
        text: "Guten Tag,\n\nfür den Druck von 500 Broschüren stellen wir Ihnen 1.240,00 € in Rechnung. Zahlbar bis zum 15. Januar.",
    },
    Case {
        name: "invoice, internet",
        right: &["Invoices"],
        from: ("Netzwerk Nord", "abrechnung@netzwerk-nord.example"),
        subject: "Ihre Internetrechnung Dezember",
        text: "Guten Tag,\n\nIhre Rechnung über 39,95 € ist da. Wir buchen den Betrag am 5. Januar von Ihrem Konto ab.",
    },
    Case {
        name: "flight",
        right: &["Travel"],
        from: ("Luftlinie", "booking@luftlinie.example"),
        subject: "Buchungsbestätigung Frankfurt – Lissabon",
        text: "Ihre Buchung ist bestätigt.\n\n18. März, Abflug 9:35 Uhr, ein Koffer inklusive. Bitte seien Sie zwei Stunden vorher am Flughafen.",
    },
    Case {
        name: "author with a folder",
        right: &["Autoren / Petra Nehls"],
        from: ("Petra Nehls", "petra.nehls@post.example"),
        subject: "Kapitel 7",
        text: "Hallo,\n\nhier kommt Kapitel 7. Am Ende bin ich noch unsicher, magst du besonders darauf schauen?\n\nPetra",
    },
    Case {
        name: "new author",
        right: &["Autoren"],
        from: ("Ingo Sasse", "ingo.sasse@post.example"),
        subject: "Manuskript: Der letzte Leuchtturm",
        text: "Sehr geehrte Damen und Herren,\n\nich habe einen Kriminalroman geschrieben und würde ihn gern bei Ihnen veröffentlichen. Die ersten 30 Seiten hängen an.\n\nIngo Sasse",
    },
    Case {
        name: "colleague",
        right: &["Team"],
        from: ("Silke", "silke@verlag-moewe.example"),
        subject: "Kaffeemaschine",
        text: "Hallo ihr Lieben,\n\ndie Kaffeemaschine ist kaputt, der Techniker kommt morgen. Wer kann ihm um 8 aufmachen?\n\nSilke",
    },
    Case {
        name: "lawyer",
        right: &["Anwalt"],
        from: ("Kanzlei Brehm", "brehm@kanzlei-brehm.example"),
        subject: "Ihr Rechtsstreit wegen Urheberrecht",
        text: "Guten Tag,\n\ndas Gericht hat den Termin auf den 9. Februar gelegt. Bitte rufen Sie mich vorher einmal an.\n\nDr. Brehm",
    },
    Case {
        name: "advertising, stationery",
        right: &[NONE],
        from: ("Büro Kompakt", "aktion@buero-kompakt.example"),
        subject: "Jahresendspurt: Papier zum halben Preis",
        text: "Jetzt zugreifen! Kopierpapier, Ordner und Stifte bis zu 50 % günstiger. Nur noch bis Silvester.\n\nAbmelden",
    },
];
