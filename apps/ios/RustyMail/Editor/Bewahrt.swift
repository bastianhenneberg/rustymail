import UIKit
import WebKit
@preconcurrency import RustyMailKern

/// Ein bewahrter Block (`Blockart.bewahrt`): Tabelle oder Layout, das der
/// Editor nicht abbilden kann — meist eine Outlook-Signatur. Er steht als
/// ein Zeichen im Text: nicht zu bearbeiten, als Ganzes zu löschen.
///
/// Gezeigt wird ein **Schnappschuss**: Das bereinigte HTML des Kerns läuft
/// einmal durch eine WebView ohne Netz und ohne Skript, das Bild davon zeichnet
/// TextKit wie jedes andere. Eine lebende WebView als Anhang-Ansicht zeigte
/// TextKit 2 in der `UITextView` nicht verlässlich an.
final class BewahrtAnhang: NSTextAttachment {
    let html: String
    /// Das HTML fertig für die WebView (Bilder eingesetzt, Richtlinie im Kopf).
    let anzeige: String
    /// Ob der Schnappschuss schon da ist; bis dahin steht ein Rahmen da.
    private(set) var fertig = false

    init(html: String, bilder: [String: Data]) {
        self.html = html
        anzeige = Self.vorbereiten(html, bilder: bilder)
        super.init(data: nil, ofType: nil)
        image = Self.platzhalter
    }

    required init?(coder: NSCoder) {
        nil
    }

    /// Die Erscheinung wechselte: neu ablichten.
    func zuruecksetzen() {
        fertig = false
    }

    func schnappschussSetzen(_ bild: UIImage) {
        image = bild
        fertig = true
    }

    /// Kein lebender Anhang: TextKit zeichnet das Bild.
    override func viewProvider(
        for parentView: UIView?,
        location: any NSTextLocation,
        textContainer: NSTextContainer?
    ) -> NSTextAttachmentViewProvider? {
        nil
    }

    override func attachmentBounds(
        for attributes: [NSAttributedString.Key: Any],
        location: any NSTextLocation,
        textContainer: NSTextContainer?,
        proposedLineFragment: CGRect,
        position: CGPoint
    ) -> CGRect {
        eingepasst(proposedLineFragment.width)
    }

    override func attachmentBounds(
        for textContainer: NSTextContainer?,
        proposedLineFragment lineFrag: CGRect,
        glyphPosition position: CGPoint,
        characterIndex charIndex: Int
    ) -> CGRect {
        eingepasst(lineFrag.width)
    }

    private func eingepasst(_ breite: CGFloat) -> CGRect {
        let groesse = image?.size ?? CGSize(width: 300, height: 64)
        let platz = max(breite - 8, 40)
        guard groesse.width > platz else { return CGRect(origin: .zero, size: groesse) }
        return CGRect(x: 0, y: 0, width: platz, height: groesse.height * platz / groesse.width)
    }

    /// Ein umrandeter leerer Kasten, solange der Schnappschuss entsteht.
    static let platzhalter: UIImage = {
        let groesse = CGSize(width: 300, height: 48)
        return UIGraphicsImageRenderer(size: groesse).image { _ in
            let pfad = UIBezierPath(roundedRect: CGRect(origin: .zero, size: groesse).insetBy(dx: 0.5, dy: 0.5), cornerRadius: 6)
            UIColor.separator.setStroke()
            pfad.setLineDash([4, 3], count: 2, phase: 0)
            pfad.stroke()
        }
    }()

    /// `cid:` → `data:`, eine Richtlinie, die nichts aus dem Netz lädt, und
    /// eine Schrift, die zum Editor passt.
    static func vorbereiten(_ html: String, bilder: [String: Data]) -> String {
        var text = html
        for (kennung, daten) in bilder where text.contains(kennung) {
            let art = medientyp(daten)
            text = text.replacingOccurrences(of: "cid:\(kennung)", with: "data:\(art);base64,\(daten.base64EncodedString())")
        }
        let richtlinie = "default-src 'none'; img-src data:; style-src 'unsafe-inline'"
        return """
        <!DOCTYPE html><html><head><meta charset="utf-8">\
        <meta http-equiv="Content-Security-Policy" content="\(richtlinie)">\
        <meta name="viewport" content="width=device-width, initial-scale=1">\
        <style>:root{color-scheme:light dark}html,body{margin:0;padding:0;background:transparent;\
        font:-apple-system-body;-webkit-text-size-adjust:none}img{max-width:100%;height:auto}</style>\
        </head><body>\(text)</body></html>
        """
    }

    private static func medientyp(_ daten: Data) -> String {
        if daten.starts(with: [0x89, 0x50, 0x4E, 0x47]) { return "image/png" }
        if daten.starts(with: [0x47, 0x49, 0x46]) { return "image/gif" }
        return "image/jpeg"
    }
}

/// Macht die Schnappschüsse der bewahrten Blöcke eines Editors. Eine
/// WebView je Block, hinter allem ins Fenster gehängt (sonst zeichnet WebKit
/// nicht), ohne Skript, ohne Speicher, nur das eigene Dokument.
@MainActor
final class Schnappschuesse: NSObject, WKNavigationDelegate {
    /// Fertige Bilder je HTML, Breite und Erscheinung — ein neu aufgebauter
    /// Editor springt dann nicht.
    private static var vorrat: [String: UIImage] = [:]
    private var laufend: [ObjectIdentifier: (WKWebView, BewahrtAnhang, String)] = [:]
    /// Meldet einen fertigen Anhang, damit der Editor ihn neu auslegt.
    var fertig: ((BewahrtAnhang) -> Void)?

    /// Alle noch offenen Blöcke in `text` aufnehmen.
    func aufnehmen(_ text: NSAttributedString, breite: CGFloat, in fenster: UIWindow?, dunkel: Bool) {
        text.enumerateAttribute(.attachment, in: NSRange(location: 0, length: text.length)) { wert, _, _ in
            guard let anhang = wert as? BewahrtAnhang, !anhang.fertig else { return }
            let schluessel = "\(dunkel ? "d" : "h")|\(Int(breite))|\(anhang.anzeige)"
            if let bild = Self.vorrat[schluessel] {
                anhang.schnappschussSetzen(bild)
                fertig?(anhang)
                return
            }
            guard let fenster, !laufend.values.contains(where: { $0.1 === anhang }) else { return }
            let einstellung = WKWebViewConfiguration()
            einstellung.defaultWebpagePreferences.allowsContentJavaScript = false
            einstellung.websiteDataStore = .nonPersistent()
            // Im Fenster, aber hinter allem: Ausserhalb des Fensters zeichnet
            // WebKit nicht, und ein Schnappschuss bliebe leer.
            let web = WKWebView(frame: CGRect(x: 0, y: 0, width: breite, height: Self.hoechstens), configuration: einstellung)
            web.isOpaque = false
            web.backgroundColor = .clear
            web.scrollView.isScrollEnabled = false
            web.isUserInteractionEnabled = false
            web.overrideUserInterfaceStyle = dunkel ? .dark : .light
            web.navigationDelegate = self
            fenster.insertSubview(web, at: 0)
            laufend[ObjectIdentifier(web)] = (web, anhang, schluessel)
            web.loadHTMLString(anhang.anzeige, baseURL: nil)
        }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        Task { await ablichten(webView) }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        aufgeben(webView)
    }

    /// Nur das eigene Dokument; jede andere Navigation fällt weg.
    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
        navigationAction.navigationType == .other ? .allow : .cancel
    }

    private func ablichten(_ web: WKWebView) async {
        guard let eintrag = laufend[ObjectIdentifier(web)] else { return }
        let anhang = eintrag.1, schluessel = eintrag.2
        // Erst messen, dann auf die volle Höhe ziehen und ablichten.
        // Gleich in voller Höhe geladen, durchsichtig: Abgelichtet wird alles,
        // abgeschnitten unter der letzten Zeile, in der etwas steht. Messen
        // und nachträgliches Vergrössern liessen WebKit leere Flächen zeichnen.
        try? await Task.sleep(for: .milliseconds(400))
        let einstellung = WKSnapshotConfiguration()
        einstellung.rect = web.bounds
        guard let bild = try? await web.takeSnapshot(configuration: einstellung),
              let zugeschnitten = Self.zuschneiden(bild)
        else {
            aufgeben(web)
            return
        }
        let gerahmt = Self.rahmen(zugeschnitten)
        Self.vorrat[schluessel] = gerahmt
        anhang.schnappschussSetzen(gerahmt)
        aufgeben(web)
        fertig?(anhang)
    }

    private func aufgeben(_ web: WKWebView) {
        laufend.removeValue(forKey: ObjectIdentifier(web))
        web.navigationDelegate = nil
        web.removeFromSuperview()
    }

    /// Höchste Höhe eines bewahrten Blocks; was darunter steht, fällt weg.
    static let hoechstens: CGFloat = 1200

    /// Von der ersten bis zur letzten Zeile mit sichtbarem Inhalt. `nil`, wenn nichts darin steht.
    static func zuschneiden(_ bild: UIImage) -> UIImage? {
        guard let quelle = bild.cgImage else { return nil }
        let breite = quelle.width, hoehe = quelle.height
        var punkte = [UInt8](repeating: 0, count: breite * hoehe * 4)
        let gezeichnet = punkte.withUnsafeMutableBytes { speicher -> Bool in
            guard let kontext = CGContext(
                data: speicher.baseAddress, width: breite, height: hoehe, bitsPerComponent: 8,
                bytesPerRow: breite * 4, space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ) else { return false }
            kontext.draw(quelle, in: CGRect(x: 0, y: 0, width: breite, height: hoehe))
            return true
        }
        guard gezeichnet else { return nil }
        // Zeile 0 im Speicher ist die oberste.
        func besetzt(_ zeile: Int) -> Bool {
            let anfang = zeile * breite * 4
            return stride(from: anfang + 3, to: anfang + breite * 4, by: 4).contains { punkte[$0] > 8 }
        }
        guard let letzte = stride(from: hoehe - 1, through: 0, by: -1).first(where: besetzt),
              let erste = (0...letzte).first(where: besetzt)
        else { return nil }
        let rand = Int(4 * bild.scale)
        let von = max(erste - rand, 0), bis = min(letzte + 1 + rand, hoehe)
        guard let teil = quelle.cropping(to: CGRect(x: 0, y: von, width: breite, height: bis - von)) else { return nil }
        return UIImage(cgImage: teil, scale: bild.scale, orientation: .up)
    }

    /// Ein dünner Rahmen zeigt: Das ist ein Ganzes, nicht zu bearbeiten.
    private static func rahmen(_ bild: UIImage) -> UIImage {
        let rand: CGFloat = 4
        let groesse = CGSize(width: bild.size.width + 2 * rand, height: bild.size.height + 2 * rand)
        return UIGraphicsImageRenderer(size: groesse).image { _ in
            bild.draw(at: CGPoint(x: rand, y: rand))
            let pfad = UIBezierPath(roundedRect: CGRect(origin: .zero, size: groesse).insetBy(dx: 0.5, dy: 0.5), cornerRadius: 6)
            UIColor.separator.setStroke()
            pfad.setLineDash([4, 3], count: 2, phase: 0)
            pfad.stroke()
        }
    }
}
