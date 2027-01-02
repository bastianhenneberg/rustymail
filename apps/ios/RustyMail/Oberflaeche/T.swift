// Generated from crates/mail-texts/texts/*.toml by `TEXTS_WRITE=1 cargo test -p mail-texts`. Do not edit.

import Foundation

/// The texts of `Localizable.xcstrings`.
enum T {
    /// Konto
    static var account: String { NSLocalizedString("account", comment: "") }
    /// Name des Kontos
    static var accountName: String { NSLocalizedString("account_name", comment: "") }
    /// Konten
    static var accounts: String { NSLocalizedString("accounts", comment: "") }
    /// Die Konten sind wieder ausgeschaltet; schalte sie unten neu ein.
    static var accountsSwitchedOffAgain: String { NSLocalizedString("accounts_switched_off_again", comment: "") }
    /// Konto hinzufügen
    static var addAccount: String { NSLocalizedString("add_account", comment: "") }
    /// Adresse
    static var address: String { NSLocalizedString("address", comment: "") }
    /// Die Adresse braucht ein @.
    static var addressNeedsAt: String { NSLocalizedString("address_needs_at", comment: "") }
    /// Links
    static var alignLeft: String { NSLocalizedString("align_left", comment: "") }
    /// Mitte
    static var alignMiddle: String { NSLocalizedString("align_middle", comment: "") }
    /// Rechts
    static var alignRight: String { NSLocalizedString("align_right", comment: "") }
    /// Ausrichtung
    static var alignment: String { NSLocalizedString("alignment", comment: "") }
    /// Immer von {sender} laden
    static func alwaysLoadFrom(_ sender: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("always_load_from", comment: ""), sender)
    }
    /// Beantwortet
    static var answered: String { NSLocalizedString("answered", comment: "") }
    /// API-Schlüssel
    static var apiKey: String { NSLocalizedString("api_key", comment: "") }
    /// API-Schlüssel (sk-ant-…)
    static var apiKeyPlaceholder: String { NSLocalizedString("api_key_placeholder", comment: "") }
    /// API-Schlüssel entfernt.
    static var apiKeyRemoved: String { NSLocalizedString("api_key_removed", comment: "") }
    /// API-Schlüssel gespeichert.
    static var apiKeySaved: String { NSLocalizedString("api_key_saved", comment: "") }
    /// Darstellung
    static var appearance: String { NSLocalizedString("appearance", comment: "") }
    /// Dunkel
    static var appearanceDark: String { NSLocalizedString("appearance_dark", comment: "") }
    /// Hell
    static var appearanceLight: String { NSLocalizedString("appearance_light", comment: "") }
    /// Wie das System
    static var appearanceSystem: String { NSLocalizedString("appearance_system", comment: "") }
    /// Übernehmen
    static var apply: String { NSLocalizedString("apply", comment: "") }
    /// Diese Absender erfahren, wann du ihre Mails öffnest.
    static var approvedSendersLearn: String { NSLocalizedString("approved_senders_learn", comment: "") }
    /// Archivieren
    static var archive: String { NSLocalizedString("archive", comment: "") }
    /// Bereich
    static var area: String { NSLocalizedString("area", comment: "") }
    /// Alle
    static var areaAll: String { NSLocalizedString("area_all", comment: "") }
    /// Geschäftlich
    static var areaBusiness: String { NSLocalizedString("area_business", comment: "") }
    /// Wofür du dieses Konto benutzt. An den Mails ändert das nichts.
    static var areaExplained: String { NSLocalizedString("area_explained", comment: "") }
    /// Privat
    static var areaPrivate: String { NSLocalizedString("area_private", comment: "") }
    /// Assistent
    static var assistant: String { NSLocalizedString("assistant", comment: "") }
    /// Für welche Konten der Assistent arbeiten darf. Er liest ein Gespräch nur, wenn du „Zusammenfassen“, „Antwort vorschlagen“, „Ordner vorschlagen“ oder bei einem Antwortvorschlag „Ändern“ drückst, und deinen eigenen Entwurfstext nur bei „Rechtschreibung“ und „Umformulieren“.
    static var assistantAccountsHint: String { NSLocalizedString("assistant_accounts_hint", comment: "") }
    /// Der Assistent ist aus.
    static var assistantIsOff: String { NSLocalizedString("assistant_is_off", comment: "") }
    /// Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt.
    static var assistantNotEnabledNothingSent: String { NSLocalizedString("assistant_not_enabled_nothing_sent", comment: "") }
    /// Fasst Gespräche zusammen, schlägt Antworten und Ordner vor, prüft die Rechtschreibung und formuliert um. Alles nur auf Knopfdruck. Gilt für dieses Gerät; welche Konten er lesen darf, steht unten.
    static var assistantPageHint: String { NSLocalizedString("assistant_page_hint", comment: "") }
    /// Zusammenfassen, Antworten und Ordner vorschlagen, Texte überarbeiten – mit Claude oder Ollama
    static var assistantSettingsHint: String { NSLocalizedString("assistant_settings_hint", comment: "") }
    /// An Anthropic (USA) geht nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.
    static var assistantTargetAnthropic: String { NSLocalizedString("assistant_target_anthropic", comment: "") }
    /// An das Ollama unter {address} geht nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.
    static func assistantTargetOllamaRemote(_ address: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("assistant_target_ollama_remote", comment: ""), address)
    }
    /// Alles bleibt auf diesem Gerät (Ollama unter {address}). Gelesen wird nur, was du auf Knopfdruck bearbeiten lässt: beim Zusammenfassen, beim Antwortvorschlag und beim Ordnervorschlag das Gespräch, beim Ordnervorschlag dazu die Namen deiner Ordner, beim Ändern eines Antwortvorschlags dazu der bisherige Vorschlag und deine Anweisungen, bei Rechtschreibung und Umformulieren dein eigener Entwurfstext.
    static func assistantTargetOllamaThisDevice(_ address: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("assistant_target_ollama_this_device", comment: ""), address)
    }
    /// Anhängen
    static var attach: String { NSLocalizedString("attach", comment: "") }
    /// Signatur anhängen
    static var attachSignature: String { NSLocalizedString("attach_signature", comment: "") }
    /// Anhang
    static var attachment: String { NSLocalizedString("attachment", comment: "") }
    /// Über der Mail
    static var attachmentsAbove: String { NSLocalizedString("attachments_above", comment: "") }
    /// Unter der Mail
    static var attachmentsBelow: String { NSLocalizedString("attachments_below", comment: "") }
    /// Anhänge
    static var attachmentsPlace: String { NSLocalizedString("attachments_place", comment: "") }
    /// Wieder neueste zuerst
    static var backToNewestFirst: String { NSLocalizedString("back_to_newest_first", comment: "") }
    /// Blindkopie
    static var bcc: String { NSLocalizedString("bcc", comment: "") }
    /// Zitat
    static var blockQuote: String { NSLocalizedString("block_quote", comment: "") }
    /// Fett
    static var bold: String { NSLocalizedString("bold", comment: "") }
    /// Aufzählung
    static var bulletedList: String { NSLocalizedString("bulleted_list", comment: "") }
    /// Abbrechen
    static var cancel: String { NSLocalizedString("cancel", comment: "") }
    /// Kopie
    static var cc: String { NSLocalizedString("cc", comment: "") }
    /// Kopie, Blindkopie
    static var ccAndBcc: String { NSLocalizedString("cc_and_bcc", comment: "") }
    /// Ändern
    static var change: String { NSLocalizedString("change", comment: "") }
    /// Prüfe die Verbindung …
    static var checkingConnection: String { NSLocalizedString("checking_connection", comment: "") }
    /// Datum wählen …
    static var chooseDate: String { NSLocalizedString("choose_date", comment: "") }
    /// Claude (Abo)
    static var claudeSubscriptionName: String { NSLocalizedString("claude_subscription_name", comment: "") }
    /// Filter aufheben
    static var clearFilter: String { NSLocalizedString("clear_filter", comment: "") }
    /// Formatierung entfernen
    static var clearFormatting: String { NSLocalizedString("clear_formatting", comment: "") }
    /// Schließen
    static var close: String { NSLocalizedString("close", comment: "") }
    /// Klappt die Nachricht zu
    static var collapsesMessage: String { NSLocalizedString("collapses_message", comment: "") }
    /// Blau
    static var colorBlue: String { NSLocalizedString("color_blue", comment: "") }
    /// Grün
    static var colorGreen: String { NSLocalizedString("color_green", comment: "") }
    /// Grau
    static var colorGrey: String { NSLocalizedString("color_grey", comment: "") }
    /// Orange
    static var colorOrange: String { NSLocalizedString("color_orange", comment: "") }
    /// Lila
    static var colorPurple: String { NSLocalizedString("color_purple", comment: "") }
    /// Rot
    static var colorRed: String { NSLocalizedString("color_red", comment: "") }
    /// Farbschema
    static var colorScheme: String { NSLocalizedString("color_scheme", comment: "") }
    /// Bienenstock
    static var colorSchemeBeehive: String { NSLocalizedString("color_scheme_beehive", comment: "") }
    /// Standard
    static var colorSchemeStandard: String { NSLocalizedString("color_scheme_standard", comment: "") }
    /// Schreiben
    static var compose: String { NSLocalizedString("compose", comment: "") }
    /// Schreiben geht gerade nicht
    static var composeUnavailable: String { NSLocalizedString("compose_unavailable", comment: "") }
    /// Verbindung wacklig: {reason}
    static func connectionShaky(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("connection_shaky", comment: ""), reason)
    }
    /// {target} Eingeschaltet am {date}.
    static func consentSince(_ target: String, _ date: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("consent_since", comment: ""), target, date)
    }
    /// Gespräch
    static var conversationOrder: String { NSLocalizedString("conversation_order", comment: "") }
    /// Konto anlegen
    static var createAccount: String { NSLocalizedString("create_account", comment: "") }
    /// Zugangsdaten nicht löschbar
    static var credentialsUndeletable: String { NSLocalizedString("credentials_undeletable", comment: "") }
    /// Zugangsdaten nicht lesbar
    static var credentialsUnreadable: String { NSLocalizedString("credentials_unreadable", comment: "") }
    /// Zugangsdaten nicht speicherbar
    static var credentialsUnsavable: String { NSLocalizedString("credentials_unsavable", comment: "") }
    /// EEEE, d. MMMM
    static var dateDayHeading: String { NSLocalizedString("date_day_heading", comment: "") }
    /// EEEE, d. MMMM yyyy
    static var dateDayHeadingYear: String { NSLocalizedString("date_day_heading_year", comment: "") }
    /// dd.MM. HH:mm
    static var dateDayMonthTime: String { NSLocalizedString("date_day_month_time", comment: "") }
    /// dd.MM.yy
    static var dateListOtherYear: String { NSLocalizedString("date_list_other_year", comment: "") }
    /// d. MMM
    static var dateListThisYear: String { NSLocalizedString("date_list_this_year", comment: "") }
    /// d. MMMM yyyy, HH:mm
    static var dateLong: String { NSLocalizedString("date_long", comment: "") }
    /// dd.MM.yyyy 'um' HH:mm
    static var dateQuote: String { NSLocalizedString("date_quote", comment: "") }
    /// Tag
    static var day: String { NSLocalizedString("day", comment: "") }
    /// Löschen
    static var delete: String { NSLocalizedString("delete", comment: "") }
    /// Endgültig löschen
    static var deletePermanently: String { NSLocalizedString("delete_permanently", comment: "") }
    /// Ist die Mail angekommen?
    static var didTheMailArrive: String { NSLocalizedString("did_the_mail_arrive", comment: "") }
    /// Verwerfen
    static var discard: String { NSLocalizedString("discard", comment: "") }
    /// Verworfen.
    static var discarded: String { NSLocalizedString("discarded", comment: "") }
    /// Verworfene Entwürfe sind weg, auch beim Server.
    static var discardedDraftsAreGone: String { NSLocalizedString("discarded_drafts_are_gone", comment: "") }
    /// Fertig
    static var done: String { NSLocalizedString("done", comment: "") }
    /// Entwurf
    static var draft: String { NSLocalizedString("draft", comment: "") }
    /// Entwurf verwerfen?
    static var draftDiscardQuestion: String { NSLocalizedString("draft_discard_question", comment: "") }
    /// Entwurf verworfen.
    static var draftDiscarded: String { NSLocalizedString("draft_discarded", comment: "") }
    /// 1 Entwurf verworfen. / {count} Entwürfe verworfen.
    static func draftsDiscarded(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("drafts_discarded", comment: ""), count)
    }
    /// Papierkorb leeren
    static var emptyTrash: String { NSLocalizedString("empty_trash", comment: "") }
    /// 1 Mail endgültig löschen? / {count} Mails endgültig löschen?
    static func emptyTrashQuestion(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("empty_trash_question", comment: ""), count)
    }
    /// Das lässt sich nicht rückgängig machen.
    static var emptyTrashWarning: String { NSLocalizedString("empty_trash_warning", comment: "") }
    /// Klappt die Nachricht auf
    static var expandsMessage: String { NSLocalizedString("expands_message", comment: "") }
    /// Modelle abrufen
    static var fetchModels: String { NSLocalizedString("fetch_models", comment: "") }
    /// Ältere vom Server holen
    static var fetchOlder: String { NSLocalizedString("fetch_older", comment: "") }
    /// Ältere Mails werden geholt …
    static var fetchingOlder: String { NSLocalizedString("fetching_older", comment: "") }
    /// Die Datei ließ sich nicht lesen.
    static var fileUnreadable: String { NSLocalizedString("file_unreadable", comment: "") }
    /// Die Datei ließ sich nicht lesen: {reason}
    static func fileUnreadableReason(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("file_unreadable_reason", comment: ""), reason)
    }
    /// Alle
    static var filterAll: String { NSLocalizedString("filter_all", comment: "") }
    /// Filtern und sortieren
    static var filterAndSort: String { NSLocalizedString("filter_and_sort", comment: "") }
    /// Markiert
    static var filterFlagged: String { NSLocalizedString("filter_flagged", comment: "") }
    /// Ungelesen
    static var filterUnread: String { NSLocalizedString("filter_unread", comment: "") }
    /// Mit Anhang
    static var filterWithAttachment: String { NSLocalizedString("filter_with_attachment", comment: "") }
    /// Markieren
    static var flag: String { NSLocalizedString("flag", comment: "") }
    /// markiert
    static var flaggedA11y: String { NSLocalizedString("flagged_a11y", comment: "") }
    /// Ordnervorschlag
    static var folderSuggestion: String { NSLocalizedString("folder_suggestion", comment: "") }
    /// Ordner
    static var folders: String { NSLocalizedString("folders", comment: "") }
    /// Serifenlos
    static var fontSansIos: String { NSLocalizedString("font_sans_ios", comment: "") }
    /// Mit Serifen
    static var fontSerif: String { NSLocalizedString("font_serif", comment: "") }
    /// Schriftgröße
    static var fontSize: String { NSLocalizedString("font_size", comment: "") }
    /// Formatiert
    static var formatted: String { NSLocalizedString("formatted", comment: "") }
    /// An {count} Stelle geht Formatierung verloren. / An {count} Stellen geht Formatierung verloren.
    static func formattingLost(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("formatting_lost", comment: ""), count)
    }
    /// Weiterleiten
    static var forward: String { NSLocalizedString("forward", comment: "") }
    /// Kopie: {cc}
    static func forwardCc(_ cc: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("forward_cc", comment: ""), cc)
    }
    /// Datum: {date}
    static func forwardDate(_ date: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("forward_date", comment: ""), date)
    }
    /// Von: {from}
    static func forwardFrom(_ from: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("forward_from", comment: ""), from)
    }
    /// ---------- Weitergeleitete Nachricht ----------
    static var forwardHeader: String { NSLocalizedString("forward_header", comment: "") }
    /// Betreff: {subject}
    static func forwardSubject(_ subject: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("forward_subject", comment: ""), subject)
    }
    /// An: {to}
    static func forwardTo(_ to: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("forward_to", comment: ""), to)
    }
    /// Aus Dateien
    static var fromFiles: String { NSLocalizedString("from_files", comment: "") }
    /// Aus Fotos
    static var fromPhotos: String { NSLocalizedString("from_photos", comment: "") }
    /// {count} Lücke ausfüllen: {gaps} / {count} Lücken ausfüllen: {gaps}
    static func gapsToFill(_ count: Int, _ gaps: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("gaps_to_fill", comment: ""), count, gaps)
    }
    /// Überschrift 1
    static var heading1: String { NSLocalizedString("heading_1", comment: "") }
    /// Überschrift 2
    static var heading2: String { NSLocalizedString("heading_2", comment: "") }
    /// Überschrift 3
    static var heading3: String { NSLocalizedString("heading_3", comment: "") }
    /// Verlauf ausblenden
    static var hideHistory: String { NSLocalizedString("hide_history", comment: "") }
    /// Tastatur ausblenden
    static var hideKeyboard: String { NSLocalizedString("hide_keyboard", comment: "") }
    /// Verlauf eingeblendet
    static var historyShown: String { NSLocalizedString("history_shown", comment: "") }
    /// Bild
    static var image: String { NSLocalizedString("image", comment: "") }
    /// Bild: {alt}
    static func imageWithAlt(_ alt: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("image_with_alt", comment: ""), alt)
    }
    /// Bilder gesperrt: Sie verraten dem Absender, wann du liest.
    static var imagesBlocked: String { NSLocalizedString("images_blocked", comment: "") }
    /// Bilder gesperrt
    static var imagesBlockedShort: String { NSLocalizedString("images_blocked_short", comment: "") }
    /// Bilder von {sender} laden automatisch.
    static func imagesLoadAutomaticallyFrom(_ sender: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("images_load_automatically_from", comment: ""), sender)
    }
    /// Signatur importieren
    static var importSignature: String { NSLocalizedString("import_signature", comment: "") }
    /// auf {name}
    static func inReplyTo(_ name: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("in_reply_to", comment: ""), name)
    }
    /// auf deine Nachricht
    static var inReplyToYou: String { NSLocalizedString("in_reply_to_you", comment: "") }
    /// Posteingang
    static var incoming: String { NSLocalizedString("incoming", comment: "") }
    /// Posteingang (IMAP)
    static var incomingImap: String { NSLocalizedString("incoming_imap", comment: "") }
    /// Einrücken
    static var indent: String { NSLocalizedString("indent", comment: "") }
    /// HTML einfügen
    static var insertHtml: String { NSLocalizedString("insert_html", comment: "") }
    /// HTML einfügen …
    static var insertHtmlEllipsis: String { NSLocalizedString("insert_html_ellipsis", comment: "") }
    /// Bild einfügen
    static var insertImage: String { NSLocalizedString("insert_image", comment: "") }
    /// Kursiv
    static var italic: String { NSLocalizedString("italic", comment: "") }
    /// Der Schlüssel liegt im Schlüsselbund dieses iPhones, nie in der Datenbank. Die App zeigt ihn nicht wieder an.
    static var keyInKeychain: String { NSLocalizedString("key_in_keychain", comment: "") }
    /// Status {status}
    static func keychainStatus(_ status: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("keychain_status", comment: ""), status)
    }
    /// Link
    static var link: String { NSLocalizedString("link", comment: "") }
    /// Erlaubt sind Adressen mit https://, http:// oder eine Mailadresse.
    static var linkAllowed: String { NSLocalizedString("link_allowed", comment: "") }
    /// https://… oder name@…
    static var linkHint: String { NSLocalizedString("link_hint", comment: "") }
    /// Diesen Link kann niemand gefahrlos öffnen.
    static var linkUnsafe: String { NSLocalizedString("link_unsafe", comment: "") }
    /// Ohne Auswahl wird die Adresse selbst der Text.
    static var linkWithoutSelection: String { NSLocalizedString("link_without_selection", comment: "") }
    /// Aus Datei laden …
    static var loadFromFile: String { NSLocalizedString("load_from_file", comment: "") }
    /// Bilder laden
    static var loadImages: String { NSLocalizedString("load_images", comment: "") }
    /// Bilder automatisch laden
    static var loadImagesAutomatically: String { NSLocalizedString("load_images_automatically", comment: "") }
    /// de_DE
    static var localeIdentifier: String { NSLocalizedString("locale_identifier", comment: "") }
    /// Die Anmeldeseite hat keine gültige Adresse.
    static var loginPageInvalidAddress: String { NSLocalizedString("login_page_invalid_address", comment: "") }
    /// Mailschrift
    static var mailFontShort: String { NSLocalizedString("mail_font_short", comment: "") }
    /// Postfach
    static var mailboxTitle: String { NSLocalizedString("mailbox_title", comment: "") }
    /// Postfächer
    static var mailboxes: String { NSLocalizedString("mailboxes", comment: "") }
    /// Als gelesen markieren
    static var markRead: String { NSLocalizedString("mark_read", comment: "") }
    /// Als Spam
    static var markSpam: String { NSLocalizedString("mark_spam", comment: "") }
    /// Als ungelesen markieren
    static var markUnread: String { NSLocalizedString("mark_unread", comment: "") }
    /// {count} Nachricht / {count} Nachrichten
    static func messageCount(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("message_count", comment: ""), count)
    }
    /// Die Nachricht ist leer.
    static var messageEmpty: String { NSLocalizedString("message_empty", comment: "") }
    /// Modell
    static var model: String { NSLocalizedString("model", comment: "") }
    /// Mehr
    static var more: String { NSLocalizedString("more", comment: "") }
    /// Mehr zu dieser Nachricht
    static var moreAboutMessage: String { NSLocalizedString("more_about_message", comment: "") }
    /// Verschieben
    static var move: String { NSLocalizedString("move", comment: "") }
    /// Verschieben nach
    static var moveTo: String { NSLocalizedString("move_to", comment: "") }
    /// Verschieben nach {name}
    static func moveToFolderNamed(_ name: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("move_to_folder_named", comment: ""), name)
    }
    /// verschoben nach {folder}
    static func movedTo(_ folder: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("moved_to", comment: ""), folder)
    }
    /// Name
    static var name: String { NSLocalizedString("name", comment: "") }
    /// Name (optional)
    static var nameOptional: String { NSLocalizedString("name_optional", comment: "") }
    /// Ohne Passwort geht es nicht.
    static var needsPassword: String { NSLocalizedString("needs_password", comment: "") }
    /// Ohne Server geht es nicht.
    static var needsServer: String { NSLocalizedString("needs_server", comment: "") }
    /// Neuer API-Schlüssel
    static var newApiKey: String { NSLocalizedString("new_api_key", comment: "") }
    /// Neue Mail
    static var newMailTitle: String { NSLocalizedString("new_mail_title", comment: "") }
    /// Neue Mails
    static var newMails: String { NSLocalizedString("new_mails", comment: "") }
    /// Gilt für die nächste neue Mail. In jeder Mail lässt es sich unter „Mehr“ umstellen.
    static var newMailsFormatExplained: String { NSLocalizedString("new_mails_format_explained", comment: "") }
    /// Neues Passwort (leer: bleibt)
    static var newPasswordKeep: String { NSLocalizedString("new_password_keep", comment: "") }
    /// Nächste Woche
    static var nextWeek: String { NSLocalizedString("next_week", comment: "") }
    /// Kein Konto in diesem Bereich.
    static var noAccountInArea: String { NSLocalizedString("no_account_in_area", comment: "") }
    /// Noch kein Konto eingerichtet.
    static var noAccountYet: String { NSLocalizedString("no_account_yet", comment: "") }
    /// Noch kein Absender. In einer Mail mit gesperrten Bildern: „Immer von … laden“.
    static var noApprovedSender: String { NSLocalizedString("no_approved_sender", comment: "") }
    /// Keine Mails mit Anhang in {folder}
    static func noAttachmentsIn(_ folder: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("no_attachments_in", comment: ""), folder)
    }
    /// Ohne Farbe
    static var noColor: String { NSLocalizedString("no_color", comment: "") }
    /// Keine Verbindung: {reason}
    static func noConnection(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("no_connection", comment: ""), reason)
    }
    /// Keine Gespräche
    static var noConversations: String { NSLocalizedString("no_conversations", comment: "") }
    /// Kein passender Ordner
    static var noFittingFolder: String { NSLocalizedString("no_fitting_folder", comment: "") }
    /// Keine markierten Mails in {folder}
    static func noFlaggedIn(_ folder: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("no_flagged_in", comment: ""), folder)
    }
    /// Keine Fehler gefunden.
    static var noMistakesFound: String { NSLocalizedString("no_mistakes_found", comment: "") }
    /// Keine älteren Mails in diesem Ordner.
    static var noOlderMails: String { NSLocalizedString("no_older_mails", comment: "") }
    /// Auf dem iPhone läuft kein Ollama: Die Adresse zeigt auf einen Rechner, den das iPhone erreicht.
    static var noOllamaOnIphone: String { NSLocalizedString("no_ollama_on_iphone", comment: "") }
    /// Es gibt noch keinen eigenen Text.
    static var noOwnTextYet: String { NSLocalizedString("no_own_text_yet", comment: "") }
    /// Nein, noch einmal senden
    static var noSendAgain: String { NSLocalizedString("no_send_again", comment: "") }
    /// Keine ungelesenen Mails in {folder}
    static func noUnreadIn(_ folder: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("no_unread_in", comment: ""), folder)
    }
    /// Nicht angehängt: {reason}
    static func notAttached(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("not_attached", comment: ""), reason)
    }
    /// Nicht geholt: {reason}
    static func notFetched(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("not_fetched", comment: ""), reason)
    }
    /// Nicht gesichert: {reason}
    static func notSaved(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("not_saved", comment: ""), reason)
    }
    /// Nicht durchsucht: {folders}
    static func notSearched(_ folders: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("not_searched", comment: ""), folders)
    }
    /// Der Text ist gleich geblieben.
    static var nothingRephrased: String { NSLocalizedString("nothing_rephrased", comment: "") }
    /// Nummerierte Liste
    static var numberedList: String { NSLocalizedString("numbered_list", comment: "") }
    /// Aus
    static var off: String { NSLocalizedString("off", comment: "") }
    /// aus
    static var offA11y: String { NSLocalizedString("off_a11y", comment: "") }
    /// Offline. Ältere Mails liegen auf dem Server.
    static var offlineOlderOnServer: String { NSLocalizedString("offline_older_on_server", comment: "") }
    /// OK
    static var ok: String { NSLocalizedString("ok", comment: "") }
    /// {count} ältere Nachricht / {count} ältere Nachrichten
    static func olderMessages(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("older_messages", comment: ""), count)
    }
    /// Dieses Ollama kennt noch kein Modell.
    static var ollamaHasNoModel: String { NSLocalizedString("ollama_has_no_model", comment: "") }
    /// Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern.
    static var ollamaMayLoadModel: String { NSLocalizedString("ollama_may_load_model", comment: "") }
    /// an
    static var onA11y: String { NSLocalizedString("on_a11y", comment: "") }
    /// Noch einmal
    static var onceMore: String { NSLocalizedString("once_more", comment: "") }
    /// Nur Mails auf diesem Gerät.
    static var onlyMailsOnDevice: String { NSLocalizedString("only_mails_on_device", comment: "") }
    /// Als Antwort öffnen
    static var openAsReply: String { NSLocalizedString("open_as_reply", comment: "") }
    /// Im Browser öffnen
    static var openInBrowser: String { NSLocalizedString("open_in_browser", comment: "") }
    /// Verweis öffnen?
    static var openLinkQuestion: String { NSLocalizedString("open_link_question", comment: "") }
    /// Öffnet den Anhang
    static var opensAttachment: String { NSLocalizedString("opens_attachment", comment: "") }
    /// Oder mit Server und Passwort:
    static var orWithServerAndPassword: String { NSLocalizedString("or_with_server_and_password", comment: "") }
    /// von Claude
    static var originClaude: String { NSLocalizedString("origin_claude", comment: "") }
    /// von Claude (Abo)
    static var originClaudeSubscription: String { NSLocalizedString("origin_claude_subscription", comment: "") }
    /// von Ollama {model}
    static func originOllama(_ model: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("origin_ollama", comment: ""), model)
    }
    /// Originalansicht
    static var originalView: String { NSLocalizedString("original_view", comment: "") }
    /// Ausrücken
    static var outdent: String { NSLocalizedString("outdent", comment: "") }
    /// Postausgang
    static var outgoing: String { NSLocalizedString("outgoing", comment: "") }
    /// Postausgang (SMTP)
    static var outgoingSmtp: String { NSLocalizedString("outgoing_smtp", comment: "") }
    /// Der Text ist zu lang für den Assistenten (Zeichen: {chars}, höchstens {limit}).
    static func ownTextTooLong(_ chars: Int, _ limit: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("own_text_too_long", comment: ""), chars, limit)
    }
    /// Absatzform
    static var paragraphStyle: String { NSLocalizedString("paragraph_style", comment: "") }
    /// Passwort
    static var password: String { NSLocalizedString("password", comment: "") }
    /// Foto
    static var photo: String { NSLocalizedString("photo", comment: "") }
    /// Das Foto kam nicht: {reason}
    static func photoFailed(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("photo_failed", comment: ""), reason)
    }
    /// Erst eine Quelle wählen.
    static var pickSourceFirst: String { NSLocalizedString("pick_source_first", comment: "") }
    /// Nur Text
    static var plainText: String { NSLocalizedString("plain_text", comment: "") }
    /// Fett, Listen, Links und Bilder gehen dabei verloren; Listen werden zu „- “, Links zu „Text <Adresse>“.
    static var plainTextLoses: String { NSLocalizedString("plain_text_loses", comment: "") }
    /// Schlichte Ansicht
    static var plainView: String { NSLocalizedString("plain_view", comment: "") }
    /// Port
    static var port: String { NSLocalizedString("port", comment: "") }
    /// Der Port für den {which} ist keine Zahl zwischen 1 und 65535.
    static func portNotANumber(_ which: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("port_not_a_number", comment: ""), which)
    }
    /// Rechtschreibung
    static var proofread: String { NSLocalizedString("proofread", comment: "") }
    /// {who} prüft die Rechtschreibung …
    static func proofreading(_ who: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("proofreading", comment: ""), who)
    }
    /// Protokoll
    static var `protocol`: String { NSLocalizedString("protocol", comment: "") }
    /// Am {date} schrieb {sender}:
    static func quoteAttribution(_ date: String, _ sender: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("quote_attribution", comment: ""), date, sender)
    }
    /// 1 zitierte Nachricht ausgeblendet, sie steht im Gespräch / {count} zitierte Nachrichten ausgeblendet, alle stehen im Gespräch
    static func quotedHidden(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("quoted_hidden", comment: ""), count)
    }
    /// Lesen
    static var reading: String { NSLocalizedString("reading", comment: "") }
    /// Gilt für alle Konten auf diesem Gerät. Die Mailschrift gilt für Mails, die selbst keine Schrift festlegen.
    static var readingSettingsExplained: String { NSLocalizedString("reading_settings_explained", comment: "") }
    /// {sentence} — nicht zurücknehmbar (ohne Message-ID)
    static func receiptNotUndoable(_ sentence: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("receipt_not_undoable", comment: ""), sentence)
    }
    /// {sentence} — {count} davon ohne Message-ID, die bleiben / {sentence} — {count} davon ohne Message-ID, die bleiben
    static func receiptSomeStay(_ sentence: String, _ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("receipt_some_stay", comment: ""), sentence, count)
    }
    /// {sentence} — der Rest nicht: {reason}
    static func receiptStopped(_ sentence: String, _ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("receipt_stopped", comment: ""), sentence, reason)
    }
    /// Wiederholen
    static var redo: String { NSLocalizedString("redo", comment: "") }
    /// Neu anmelden: {reason}
    static func reloginReason(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("relogin_reason", comment: ""), reason)
    }
    /// Entfernen
    static var remove: String { NSLocalizedString("remove", comment: "") }
    /// Konto entfernen
    static var removeAccount: String { NSLocalizedString("remove_account", comment: "") }
    /// Die Post bleibt beim Server. Auf diesem Gerät verschwinden Bestand, Entwürfe und das Passwort.
    static var removeAccountExplained: String { NSLocalizedString("remove_account_explained", comment: "") }
    /// Konto entfernen?
    static var removeAccountQuestion: String { NSLocalizedString("remove_account_question", comment: "") }
    /// {item} entfernen
    static func removeItem(_ item: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("remove_item", comment: ""), item)
    }
    /// Link entfernen
    static var removeLink: String { NSLocalizedString("remove_link", comment: "") }
    /// Umformulieren
    static var rephrase: String { NSLocalizedString("rephrase", comment: "") }
    /// Umformulieren:
    static var rephraseHow: String { NSLocalizedString("rephrase_how", comment: "") }
    /// {who} formuliert um …
    static func rephrasing(_ who: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("rephrasing", comment: ""), who)
    }
    /// Antworten
    static var reply: String { NSLocalizedString("reply", comment: "") }
    /// Allen antworten
    static var replyAll: String { NSLocalizedString("reply_all", comment: "") }
    /// Antwortvorschlag
    static var replySuggestion: String { NSLocalizedString("reply_suggestion", comment: "") }
    /// Der Vorschlag liegt bereit. Er wird ein Entwurf; gesendet wird erst, wenn du auf „Senden“ drückst.
    static var replySuggestionReady: String { NSLocalizedString("reply_suggestion_ready", comment: "") }
    /// Erneut versuchen
    static var retry: String { NSLocalizedString("retry", comment: "") }
    /// Ändern
    static var reviseReply: String { NSLocalizedString("revise_reply", comment: "") }
    /// Was soll anders sein? Zum Beispiel: fünf Termine vorschlagen
    static var reviseReplyPlaceholder: String { NSLocalizedString("revise_reply_placeholder", comment: "") }
    /// Gespräch, Entwurf und Anweisungen sind zusammen zu lang für den Assistenten (Zeichen: {chars}, höchstens {limit}). Fass dich kürzer oder lass die Antwort neu vorschlagen.
    static func reviseTooLong(_ chars: Int, _ limit: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("revise_too_long", comment: ""), chars, limit)
    }
    /// Eingearbeitet: {instructions}
    static func revisedBy(_ instructions: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("revised_by", comment: ""), instructions)
    }
    /// {who} überarbeitet den Vorschlag …
    static func revisingReply(_ who: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("revising_reply", comment: ""), who)
    }
    /// Übernommen
    static var revisionApplied: String { NSLocalizedString("revision_applied", comment: "") }
    /// Speichern
    static var save: String { NSLocalizedString("save", comment: "") }
    /// Sichern
    static var saveAccount: String { NSLocalizedString("save_account", comment: "") }
    /// Gespeichert
    static var saved: String { NSLocalizedString("saved", comment: "") }
    /// Gespeichert. {sentence}
    static func savedSentence(_ sentence: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("saved_sentence", comment: ""), sentence)
    }
    /// Suche
    static var search: String { NSLocalizedString("search", comment: "") }
    /// Suchen
    static var searchAction: String { NSLocalizedString("search_action", comment: "") }
    /// Auch auf dem Server suchen
    static var searchOnServer: String { NSLocalizedString("search_on_server", comment: "") }
    /// Betreff, Absender, Text
    static var searchPrompt: String { NSLocalizedString("search_prompt", comment: "") }
    /// Auf dem Server gesucht.
    static var searchedOnServerDone: String { NSLocalizedString("searched_on_server_done", comment: "") }
    /// Suche auf dem Server …
    static var searchingOnServer: String { NSLocalizedString("searching_on_server", comment: "") }
    /// Auswählen
    static var select: String { NSLocalizedString("select", comment: "") }
    /// Alle auswählen
    static var selectAll: String { NSLocalizedString("select_all", comment: "") }
    /// Keine auswählen
    static var selectNone: String { NSLocalizedString("select_none", comment: "") }
    /// {count} ausgewählt / {count} ausgewählt
    static func selectedCount(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("selected_count", comment: ""), count)
    }
    /// Markiert ist nur Zitat oder Signatur. Der Assistent ändert nur deinen eigenen Text.
    static var selectionNotOwnText: String { NSLocalizedString("selection_not_own_text", comment: "") }
    /// Senden
    static var send: String { NSLocalizedString("send", comment: "") }
    /// Absendername
    static var senderName: String { NSLocalizedString("sender_name", comment: "") }
    /// Absender nicht bestätigt
    static var senderNotVerifiedShort: String { NSLocalizedString("sender_not_verified_short", comment: "") }
    /// Absender nicht bestätigt, Bilder bleiben aus. Die Mail nennt {sender}, aber dein Mailserver konnte das nicht bestätigen.
    static func senderUnverifiedImagesOff(_ sender: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("sender_unverified_images_off", comment: ""), sender)
    }
    /// Beim letzten Versuch brach der Versand ab, und ob die Mail draussen ist, ist unklar. In „Gesendet“ lag sie nicht.
    static var sendingBrokeOffUnclear: String { NSLocalizedString("sending_broke_off_unclear", comment: "") }
    /// Gesendet.
    static var sentDone: String { NSLocalizedString("sent_done", comment: "") }
    /// Server
    static var server: String { NSLocalizedString("server", comment: "") }
    /// Server, z. B. imap.example.org
    static var serverExampleImap: String { NSLocalizedString("server_example_imap", comment: "") }
    /// Server, z. B. smtp.example.org
    static var serverExampleSmtp: String { NSLocalizedString("server_example_smtp", comment: "") }
    /// Server (JMAP)
    static var serverJmap: String { NSLocalizedString("server_jmap", comment: "") }
    /// Setzen
    static var setLink: String { NSLocalizedString("set_link", comment: "") }
    /// Konto einrichten
    static var setUpAccount: String { NSLocalizedString("set_up_account", comment: "") }
    /// Einstellungen
    static var settings: String { NSLocalizedString("settings", comment: "") }
    /// Einstellungen → Assistent
    static var settingsAssistant: String { NSLocalizedString("settings_assistant", comment: "") }
    /// Teilen
    static var share: String { NSLocalizedString("share", comment: "") }
    /// {file} teilen
    static func shareFile(_ file: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("share_file", comment: ""), file)
    }
    /// Signatur kürzen
    static var shortenSignature: String { NSLocalizedString("shorten_signature", comment: "") }
    /// Anzeigen
    static var show: String { NSLocalizedString("show", comment: "") }
    /// Adresse anzeigen
    static var showAddress: String { NSLocalizedString("show_address", comment: "") }
    /// Verlauf zeigen
    static var showHistory: String { NSLocalizedString("show_history", comment: "") }
    /// Signatur
    static var signature: String { NSLocalizedString("signature", comment: "") }
    /// Signatur wie zuvor: {row}
    static func signatureAsBefore(_ row: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("signature_as_before", comment: ""), row)
    }
    /// Steht unter neuen Mails und über dem Zitat. Tabellen aus einer importierten Signatur bleiben genau so erhalten; sie sind umrandet und nur als Ganzes zu löschen.
    static var signatureExplained: String { NSLocalizedString("signature_explained", comment: "") }
    /// Unter jeder neuen Mail (leer: keine)
    static var signatureHint: String { NSLocalizedString("signature_hint", comment: "") }
    /// Angemeldet über den Browser — Server und Passwort verwaltet der Anbieter.
    static var signedInViaBrowser: String { NSLocalizedString("signed_in_via_browser", comment: "") }
    /// Anmeldung bei {provider} im Browser …
    static func signingInWithInBrowser(_ provider: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("signing_in_with_in_browser", comment: ""), provider)
    }
    /// Groß
    static var sizeLarge: String { NSLocalizedString("size_large", comment: "") }
    /// Normal
    static var sizeNormal: String { NSLocalizedString("size_normal", comment: "") }
    /// Klein
    static var sizeSmall: String { NSLocalizedString("size_small", comment: "") }
    /// Schlummern
    static var snooze: String { NSLocalizedString("snooze", comment: "") }
    /// Schlummern bis
    static var snoozeUntil: String { NSLocalizedString("snooze_until", comment: "") }
    /// Schlummert bis {when}
    static func snoozedUntilLabel(_ when: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("snoozed_until_label", comment: ""), when)
    }
    /// anderswo
    static var somewhereElse: String { NSLocalizedString("somewhere_else", comment: "") }
    /// Neueste zuerst
    static var sortNewestFirst: String { NSLocalizedString("sort_newest_first", comment: "") }
    /// Älteste zuerst
    static var sortOldestFirst: String { NSLocalizedString("sort_oldest_first", comment: "") }
    /// Absender A–Z
    static var sortSender: String { NSLocalizedString("sort_sender", comment: "") }
    /// Sortieren (dieser Ordner)
    static var sortThisFolder: String { NSLocalizedString("sort_this_folder", comment: "") }
    /// Quelle
    static var source: String { NSLocalizedString("source", comment: "") }
    /// Welches Modell der Assistent benutzt. Ohne Quelle ist RustyMail ein Mail-Client ohne Assistent.
    static var sourceExplained: String { NSLocalizedString("source_explained", comment: "") }
    /// STARTTLS statt TLS
    static var starttlsInsteadOfTls: String { NSLocalizedString("starttls_instead_of_tls", comment: "") }
    /// Nicht mehr automatisch laden
    static var stopLoadingAutomatically: String { NSLocalizedString("stop_loading_automatically", comment: "") }
    /// Durchgestrichen
    static var strikethrough: String { NSLocalizedString("strikethrough", comment: "") }
    /// Betreff
    static var subject: String { NSLocalizedString("subject", comment: "") }
    /// (ohne Betreff)
    static var subjectMissing: String { NSLocalizedString("subject_missing", comment: "") }
    /// Ordner vorschlagen
    static var suggestFolder: String { NSLocalizedString("suggest_folder", comment: "") }
    /// Antwort vorschlagen
    static var suggestReply: String { NSLocalizedString("suggest_reply", comment: "") }
    /// {who} sucht einen passenden Ordner …
    static func suggestingFolder(_ who: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("suggesting_folder", comment: ""), who)
    }
    /// {who} schreibt einen Antwortvorschlag …
    static func suggestingReply(_ who: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("suggesting_reply", comment: ""), who)
    }
    /// Vorschlag {origin} · bitte prüfen
    static func suggestionCheck(_ origin: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("suggestion_check", comment: ""), origin)
    }
    /// Zusammenfassen
    static var summarize: String { NSLocalizedString("summarize", comment: "") }
    /// {who} fasst zusammen …
    static func summarizing(_ who: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("summarizing", comment: ""), who)
    }
    /// {who} fasst zusammen … Ist das Modell noch nicht geladen, lädt Ollama es zuerst; das kann eine Weile dauern.
    static func summarizingOllama(_ who: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("summarizing_ollama", comment: ""), who)
    }
    /// Zusammenfassung
    static var summary: String { NSLocalizedString("summary", comment: "") }
    /// Wechselst du zu einem anderen Ziel, musst du den Assistenten für jedes Konto neu einschalten.
    static var switchTargetWarning: String { NSLocalizedString("switch_target_warning", comment: "") }
    /// {account} jetzt abgleichen
    static func syncAccountNow(_ account: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("sync_account_now", comment: ""), account)
    }
    /// Wird abgeglichen …
    static var syncing: String { NSLocalizedString("syncing", comment: "") }
    /// {count} Bild(er) von fremden Servern übernehmen / {count} Bild(er) von fremden Servern übernehmen
    static func takeOverForeignImages(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("take_over_foreign_images", comment: ""), count)
    }
    /// Tests laufen.
    static var testsRunning: String { NSLocalizedString("tests_running", comment: "") }
    /// Text
    static var text: String { NSLocalizedString("text", comment: "") }
    /// Neu
    static var textAfter: String { NSLocalizedString("text_after", comment: "") }
    /// Bisher
    static var textBefore: String { NSLocalizedString("text_before", comment: "") }
    /// Der Text hat sich seit der Anfrage geändert. Es wurde nichts eingesetzt.
    static var textChangedSince: String { NSLocalizedString("text_changed_since", comment: "") }
    /// Textfarbe
    static var textColor: String { NSLocalizedString("text_color", comment: "") }
    /// Heute Abend
    static var thisEvening: String { NSLocalizedString("this_evening", comment: "") }
    /// diesem Ordner
    static var thisFolder: String { NSLocalizedString("this_folder", comment: "") }
    /// {count} Gespräch archiviert / {count} Gespräche archiviert
    static func threadsArchived(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("threads_archived", comment: ""), count)
    }
    /// {count} Gespräch gelöscht / {count} Gespräche gelöscht
    static func threadsDeleted(_ count: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("threads_deleted", comment: ""), count)
    }
    /// {count} Gespräch verschoben nach {folder} / {count} Gespräche verschoben nach {folder}
    static func threadsMovedTo(_ count: Int, _ folder: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("threads_moved_to", comment: ""), count, folder)
    }
    /// {count} Gespräch schlummert bis {when} / {count} Gespräche schlummern bis {when}
    static func threadsSnoozedUntil(_ count: Int, _ when: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("threads_snoozed_until", comment: ""), count, when)
    }
    /// An
    static var toField: String { NSLocalizedString("to_field", comment: "") }
    /// an {names}
    static func toNames(_ names: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("to_names", comment: ""), names)
    }
    /// Heute
    static var today: String { NSLocalizedString("today", comment: "") }
    /// morgen {time}
    static func tomorrowAt(_ time: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("tomorrow_at", comment: ""), time)
    }
    /// Morgen früh
    static var tomorrowMorning: String { NSLocalizedString("tomorrow_morning", comment: "") }
    /// klarer
    static var toneClearer: String { NSLocalizedString("tone_clearer", comment: "") }
    /// freundlicher
    static var toneFriendlier: String { NSLocalizedString("tone_friendlier", comment: "") }
    /// lockerer
    static var toneMoreCasual: String { NSLocalizedString("tone_more_casual", comment: "") }
    /// förmlicher
    static var toneMoreFormal: String { NSLocalizedString("tone_more_formal", comment: "") }
    /// kürzer
    static var toneShorter: String { NSLocalizedString("tone_shorter", comment: "") }
    /// Der Papierkorb ist schon leer.
    static var trashAlreadyEmpty: String { NSLocalizedString("trash_already_empty", comment: "") }
    /// Zähle die Mails im Papierkorb …
    static var trashCounting: String { NSLocalizedString("trash_counting", comment: "") }
    /// Papierkorb geleert.
    static var trashEmptied: String { NSLocalizedString("trash_emptied", comment: "") }
    /// Papierkorb wird geleert …
    static var trashEmptying: String { NSLocalizedString("trash_emptying", comment: "") }
    /// Papierkorb wird geleert … {done}/{total}
    static func trashEmptyingProgress(_ done: Int, _ total: Int) -> String {
        String.localizedStringWithFormat(NSLocalizedString("trash_emptying_progress", comment: ""), done, total)
    }
    /// Papierkorb nicht geleert, es wurde nichts gelöscht. {reason}
    static func trashNotEmptied(_ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("trash_not_emptied", comment: ""), reason)
    }
    /// Papierkorb nicht ganz geleert, noch da: {left} (von {total}). {reason}
    static func trashNotFullyEmptied(_ left: Int, _ total: Int, _ reason: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("trash_not_fully_emptied", comment: ""), left, total, reason)
    }
    /// Als gesendet behandelt.
    static var treatedAsSent: String { NSLocalizedString("treated_as_sent", comment: "") }
    /// Unterstrichen
    static var underlined: String { NSLocalizedString("underlined", comment: "") }
    /// Rückgängig
    static var undo: String { NSLocalizedString("undo", comment: "") }
    /// Unerwarteter Fehler in der App: {kind}
    static func unexpectedAppError(_ kind: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("unexpected_app_error", comment: ""), kind)
    }
    /// Markierung entfernen
    static var unflag: String { NSLocalizedString("unflag", comment: "") }
    /// (unbekannt)
    static var unknownSender: String { NSLocalizedString("unknown_sender", comment: "") }
    /// ungelesen
    static var unreadA11y: String { NSLocalizedString("unread_a11y", comment: "") }
    /// Benutzer (leer: die Adresse)
    static var userEmptyIsAddress: String { NSLocalizedString("user_empty_is_address", comment: "") }
    /// Anzeige
    static var viewOptions: String { NSLocalizedString("view_options", comment: "") }
    /// Ansehen
    static var viewSignature: String { NSLocalizedString("view_signature", comment: "") }
    /// {weekday} {date}
    static func weekdayAndDate(_ weekday: String, _ date: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("weekday_and_date", comment: ""), weekday, date)
    }
    /// Fr
    static var weekdayShortFriday: String { NSLocalizedString("weekday_short_friday", comment: "") }
    /// Mo
    static var weekdayShortMonday: String { NSLocalizedString("weekday_short_monday", comment: "") }
    /// Sa
    static var weekdayShortSaturday: String { NSLocalizedString("weekday_short_saturday", comment: "") }
    /// So
    static var weekdayShortSunday: String { NSLocalizedString("weekday_short_sunday", comment: "") }
    /// Do
    static var weekdayShortThursday: String { NSLocalizedString("weekday_short_thursday", comment: "") }
    /// Di
    static var weekdayShortTuesday: String { NSLocalizedString("weekday_short_tuesday", comment: "") }
    /// Mi
    static var weekdayShortWednesday: String { NSLocalizedString("weekday_short_wednesday", comment: "") }
    /// Ganze Signatur
    static var wholeSignature: String { NSLocalizedString("whole_signature", comment: "") }
    /// mit Anhang
    static var withAttachmentA11y: String { NSLocalizedString("with_attachment_a11y", comment: "") }
    /// Mit {provider}
    static func withProvider(_ provider: String) -> String {
        String.localizedStringWithFormat(NSLocalizedString("with_provider", comment: ""), provider)
    }
    /// Als reinen Text schreiben?
    static var writePlainQuestion: String { NSLocalizedString("write_plain_question", comment: "") }
    /// Schreibweise
    static var writingMode: String { NSLocalizedString("writing_mode", comment: "") }
    /// Ja, sie ist gesendet
    static var yesItWasSent: String { NSLocalizedString("yes_it_was_sent", comment: "") }
    /// Gestern
    static var yesterday: String { NSLocalizedString("yesterday", comment: "") }
    /// Du
    static var you: String { NSLocalizedString("you", comment: "") }
}
