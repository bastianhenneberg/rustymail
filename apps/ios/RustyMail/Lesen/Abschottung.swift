import Foundation
@preconcurrency import RustyMailKern

/// Was die WebView der Originalansicht laden darf — als reine Logik, ohne
/// WebView, damit es sich ohne Simulator prüfen lässt. Dieselben Regeln wie
/// unter Android (`Abschottung.kt`), mit den Mitteln von WebKit:
///
/// **Die WebView geht nie selbst ins Netz.** Eine Regelliste sperrt jede
/// Adresse ausser den eigenen Schemata, `data:` und `about:`. Inline-Bilder
/// (`cid:`) werden zu `rm-cid:`, und erst nach Zustimmung werden fremde
/// Bildadressen zu `rm-fremd:`; beide beantwortet die App über den Kern —
/// derselbe TLS-Weg wie der Mailabruf. Dazu, doppelt genäht: eine
/// Content-Security-Policy im Dokument und kein JavaScript.
enum Abschottung {
    static let cidSchema = "rm-cid"
    static let fremdSchema = "rm-fremd"
    /// Unter dieser Adresse liegt das Dokument; sie wird nie aufgelöst.
    static let dokumentSchema = "rm-doc"
    static let dokumentAdresse = URL(string: "rm-doc://original/")!

    /// Ob das HTML Bilder oder Hintergründe von fremden Servern lädt.
    static func hatFremdes(_ html: String) -> Bool {
        fremd.firstMatch(in: html, range: NSRange(html.startIndex..., in: html)) != nil
    }

    /// Ohne Zustimmung nur Inline-Bilder und `data:`; Skript, Schriften, Formulare nie.
    static func richtlinie(fremdeErlaubt: Bool) -> String {
        let bilder = fremdeErlaubt ? "data: \(cidSchema): \(fremdSchema):" : "data: \(cidSchema):"
        return "default-src 'none'; img-src \(bilder); style-src 'unsafe-inline'; "
            + "font-src 'none'; script-src 'none'; form-action 'none'; base-uri 'none'"
    }

    /// Das bereinigte HTML des Kerns, fertig für die WebView: Inline-Bilder
    /// umgeschrieben, fremde nur mit Zustimmung, eine CSP im Kopf.
    ///
    /// Der Kopf mit der CSP steht vor allem, was aus der Mail kommt (nur ihr
    /// Doctype bleibt davor, sonst fiele sie in den Quirks-Modus). Ihn im HTML
    /// der Mail zu suchen, ginge nicht: Bei `<head title=">">` landete die CSP
    /// im Attributwert, und dort gilt sie nicht. Der `<head>` der Mail kommt
    /// danach in den Modus „nach dem Kopf“; ihre `<style>` und `<title>` hängt
    /// der Parser trotzdem in den echten Kopf, die Darstellung bleibt.
    static func vorbereiten(_ html: String, fremdeErlaubt: Bool, breite: Int? = nil, font: GenericFamily = .sansSerif) -> String {
        var text = ersetzen(cid, in: html) { treffer, quelle in
            "\(cidSchema):" + kodiert(quelle.substring(with: treffer.range(at: 1)))
        }
        if fremdeErlaubt {
            text = umleiten(text)
        }
        // Die CSP gilt nur im <head>; ausserhalb wird sie verworfen.
        let ns = text as NSString
        let davor = doctype.firstMatch(in: text, range: NSRange(location: 0, length: ns.length))
        let stelle = davor.map { NSMaxRange($0.range) } ?? 0
        return ns.replacingCharacters(in: NSRange(location: stelle, length: 0), with: kopf(fremdeErlaubt: fremdeErlaubt, breite: breite, font: font))
    }

    /// Was vor der Mail steht: die CSP, die Breite, der Grundstil.
    ///
    /// `breite` ist die der Mail, wenn sie breiter ist als das Telefon: Nur
    /// dann verkleinert WebKit sie. Bei `device-width` liesse es sie rechts
    /// über den Rand laufen.
    static func kopf(fremdeErlaubt: Bool, breite: Int? = nil, font: GenericFamily = .sansSerif) -> String {
        "<head><meta http-equiv=\"Content-Security-Policy\" content=\"\(richtlinie(fremdeErlaubt: fremdeErlaubt))\">"
            + "<meta name=\"viewport\" content=\"width=\(breite.map(String.init) ?? "device-width")\"><style>\(grundstil(font))</style></head>"
    }

    /// Steht vor den Stilen der Mail, verliert also gegen ihre Angaben. Lange
    /// Codezeilen und Adressen brechen um: Sonst richtet sich die Breite des
    /// Blatts nach ihnen, und die ganze Mail würde winzig.
    ///
    /// Nennt die Mail keine Schrift, steht sie in der Mailschrift aus den
    /// Einstellungen, vorgegeben serifenlos — wie auf dem Desktop (#11585).
    ///
    /// Ausnahme ist die Höhe (`!important`): Das Blatt ist so hoch wie die
    /// Mail — eine Mail, die so hoch sein will wie das Blatt, hätte keine.
    private static func grundstil(_ font: GenericFamily) -> String {
        "html{font-family:\(font.css)}pre{white-space:pre-wrap}body{overflow-wrap:break-word}"
            + "html:root,html:root>body{height:auto!important;min-height:0!important}"
    }

    /// Was eine Anfrage der WebView will.
    enum Anfrage: Equatable, Sendable {
        case inline(contentId: String)
        case fremd(adresse: String)
        case abgelehnt
    }

    /// Deutet eine Anfrage. Fremdes nur mit Zustimmung und nie an `.invalid`.
    static func deuten(_ adresse: URL, fremdeErlaubt: Bool) -> Anfrage {
        let text = adresse.absoluteString
        switch adresse.scheme?.lowercased() {
        case cidSchema:
            guard let kennung = entkodiert(text), !kennung.isEmpty else { return .abgelehnt }
            return .inline(contentId: kennung)
        case fremdSchema:
            guard fremdeErlaubt,
                  let ziel = entkodiert(text),
                  let url = URL(string: ziel),
                  let schema = url.scheme?.lowercased(), schema == "https" || schema == "http",
                  let host = url.host(), !host.lowercased().hasSuffix(".invalid")
            else { return .abgelehnt }
            return .fremd(adresse: ziel)
        default:
            return .abgelehnt
        }
    }

    /// Nur Bilder: Was der Kern sonst liefert, ist hier nicht gefragt.
    static func nurBild(_ inhalt: AttachmentContent?) -> AttachmentContent? {
        guard let inhalt, inhalt.mediaType.lowercased().hasPrefix("image/") else { return nil }
        return inhalt
    }

    /// Die Regelliste für WebKit: erst alles sperren, dann die eigenen Wege
    /// frei. WebKit kennt in `url-filter` kein `|` — daher je Weg eine Regel.
    static let regelliste: String = {
        let frei = ["^\(cidSchema):", "^\(fremdSchema):", "^\(dokumentSchema):", "^data:", "^about:"]
        let regeln = [#"{"trigger":{"url-filter":".*"},"action":{"type":"block"}}"#]
            + frei.map { #"{"trigger":{"url-filter":"\#($0)"},"action":{"type":"ignore-previous-rules"}}"# }
        return "[" + regeln.joined(separator: ",") + "]"
    }()

    // MARK: Umschreiben


    private static let cid = muster(#"(?i)\bcid:([^"'\s)>]+)"#)
    private static let fremd = muster(
        #"(?i)(?:\b(?:src|background|poster)\s*=\s*["']?\s*|url\(\s*["']?\s*|\bsrcset\s*=\s*["']?[^"']*?)https?://"#
    )
    private static let attribut = muster(#"(?i)(\b(?:src|background|poster)\s*=\s*["']?\s*)(https?://[^"'\s>]+)"#)
    private static let stil = muster(#"(?i)(url\(\s*["']?\s*)(https?://[^"')\s]+)"#)
    private static let srcset = muster(#"(?i)(\bsrcset\s*=\s*)("[^"]*"|'[^']*')"#)
    private static let adresse = muster(#"(?i)https?://[^\s,"']+"#)
    /// Ein Doctype ganz vorn. Davor nur, was der HTML-Parser als Leerraum
    /// überliest — `\s` kennte auch den vertikalen Tab, und der ist Text: Danach
    /// zählte der Doctype nicht mehr, und unser `<head>` stünde im `<body>`. Der
    /// Doctype endet am ersten `>`, auch in Anführungszeichen.
    private static let doctype = muster(#"(?i)^[\t\n\f\r ]*<!doctype[^>]*>"#)

    /// Fremde Bildadressen auf `rm-fremd:` — nur in Bild-Zusammenhängen, nie im
    /// Text, damit eine geschriebene Adresse so stehen bleibt, wie sie ist.
    private static func umleiten(_ html: String) -> String {
        var text = ersetzen(attribut, in: html) { treffer, quelle in
            quelle.substring(with: treffer.range(at: 1)) + fremdAdresse(quelle.substring(with: treffer.range(at: 2)))
        }
        text = ersetzen(stil, in: text) { treffer, quelle in
            quelle.substring(with: treffer.range(at: 1)) + fremdAdresse(quelle.substring(with: treffer.range(at: 2)))
        }
        return ersetzen(srcset, in: text) { treffer, quelle in
            let wert = quelle.substring(with: treffer.range(at: 2))
            return quelle.substring(with: treffer.range(at: 1)) + ersetzen(adresse, in: wert) { innen, werte in
                fremdAdresse(werte.substring(with: innen.range))
            }
        }
    }

    /// In einem Attribut steht `&amp;`; gemeint ist `&`.
    private static func fremdAdresse(_ roh: String) -> String {
        "\(fremdSchema):" + kodiert(roh.replacingOccurrences(of: "&amp;", with: "&"))
    }

    private static func kodiert(_ text: String) -> String {
        text.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
    }

    private static func entkodiert(_ text: String) -> String? {
        guard let doppelpunkt = text.firstIndex(of: ":") else { return nil }
        var rest = text[text.index(after: doppelpunkt)...]
        // `rm-cid://x` statt `rm-cid:x` — so, falls etwas die Adresse auffüllt.
        while rest.hasPrefix("/") { rest = rest.dropFirst() }
        return String(rest).removingPercentEncoding
    }

    private static func muster(_ text: String) -> NSRegularExpression {
        // Feste Muster: Ein Fehler hier ist ein Fehler im Quelltext und fällt im ersten Test auf.
        try! NSRegularExpression(pattern: text)
    }

    private static func ersetzen(
        _ muster: NSRegularExpression,
        in text: String,
        mit neu: (NSTextCheckingResult, NSString) -> String
    ) -> String {
        let quelle = text as NSString
        var ergebnis = ""
        var bis = 0
        for treffer in muster.matches(in: text, range: NSRange(location: 0, length: quelle.length)) {
            ergebnis += quelle.substring(with: NSRange(location: bis, length: treffer.range.location - bis))
            ergebnis += neu(treffer, quelle)
            bis = NSMaxRange(treffer.range)
        }
        return ergebnis + quelle.substring(from: bis)
    }
}
