import Foundation
import Testing
import UIKit
import WebKit
@testable import RustyMail

/// Was die Abschottung in einer echten WebView bewirkt — nicht nur, welcher
/// Text entsteht. Läuft im Simulator, im Fenster der Test-App.
@MainActor
@Suite("WebKit", .serialized)
struct WebKitTests {
    /// `<head title=">">`: Die CSP muss trotzdem greifen. Ein Inline-Bild lädt
    /// (die CSP erlaubt `rm-cid:`), ein Bild über `rm-fremd:` nicht — das
    /// fragt die WebView nur an, wenn keine CSP gilt.
    @Test func cspGreiftAuchBeiSpitzerKlammerImKopfDerMail() async throws {
        let quelle = Zaehler()
        let web = abgeschottet(quelle)
        let wurzel = try #require(fenster())
        wurzel.insertSubview(web, at: 0)
        defer { web.removeFromSuperview() }
        let mail = #"<head title=">"><body><p>Hallo</p><img src="cid:logo@x"><img src="rm-fremd:https%3A%2F%2Ftracker%2Eexample%2Fp%2Egif"></body>"#
        let dokument = Abschottung.vorbereiten(mail, fremdeErlaubt: false)
        web.loadHTMLString(dokument, baseURL: Abschottung.dokumentAdresse)
        try await geladen(web)
        ablegen(text: "HTML-Anfang:\n\(dokument.prefix(400))\n\nAngefragt:\n\(quelle.gefragt.joined(separator: "\n"))\n", "csp-beleg")
        #expect(quelle.gefragt.contains { $0.hasPrefix("rm-cid:") }, "Bilder laden überhaupt")
        #expect(!quelle.gefragt.contains { $0.hasPrefix("rm-fremd:") }, "Die CSP sperrt das fremde Bild")
    }

    /// Gegenprobe ohne CSP: Dieselbe WebView fragt `rm-fremd:` an — der Test
    /// oben kann also rot werden.
    @Test func ohneCspFragtDieWebViewDasFremdeBildAn() async throws {
        let quelle = Zaehler()
        let web = abgeschottet(quelle)
        web.loadHTMLString(#"<body><img src="rm-fremd:https%3A%2F%2Ftracker%2Eexample%2Fp%2Egif"></body>"#, baseURL: Abschottung.dokumentAdresse)
        try await geladen(web)
        #expect(quelle.gefragt.contains { $0.hasPrefix("rm-fremd:") })
    }

    /// Eine gewöhnliche Mail sieht mit dem vorgesetzten Kopf genauso aus wie
    /// mit der CSP in ihrem eigenen `<head>` (so setzte die App sie bisher):
    /// Pixel für Pixel, mit Doctype (Standardmodus) und ohne (Quirks).
    @Test(arguments: [("newsletter", WebKitTests.newsletter), ("ohne-doctype", WebKitTests.ohneDoctype)])
    func gewoehnlicheMailSiehtAusWieVorher(name: String, mail: String) async throws {
        let meta = "<meta http-equiv=\"Content-Security-Policy\" content=\"\(Abschottung.richtlinie(fremdeErlaubt: false))\">"
            + "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
        let jetzt = Abschottung.vorbereiten(mail, fremdeErlaubt: false)
        // Bisher: dasselbe Dokument (samt umgeschriebener Inline-Bilder), die
        // CSP aber im `<head>` der Mail statt in einem eigenen davor.
        let ohneKopf = jetzt.replacingOccurrences(of: "<head>" + meta + "</head>", with: "")
        #expect(ohneKopf != jetzt, "unser Kopf steht vorn")
        let bisher = ohneKopf.replacingOccurrences(of: "<head>", with: "<head>" + meta)
        #expect(bisher != ohneKopf)
        let alt = try await bild(bisher)
        let neu = try await bild(jetzt)
        let leer = try await bild("<!DOCTYPE html><html><head></head><body><p></p></body></html>")
        ablegen(alt, "\(name)-bisher")
        ablegen(neu, "\(name)-jetzt")
        #expect(alt.pngData() == neu.pngData(), "\(name): gleiches Bild")
        #expect(neu.pngData() != leer.pngData(), "\(name): es ist etwas zu sehen")
    }

    /// Die Signaturvorschau zeigt ihr Dokument; ein Link darin navigiert nicht.
    @Test func signaturvorschauNavigiertNicht() async throws {
        let web = SignaturAnsicht.webAnsicht()
        let wurzel = try #require(fenster())
        web.frame = CGRect(x: 0, y: 0, width: 360, height: 220)
        wurzel.insertSubview(web, at: 0)
        defer { web.removeFromSuperview() }
        let html = #"<p>Max Muster</p><p><a id="weg" href="about:blank?weiter">Webseite</a> <a id="fremd" href="https://rustymail.invalid/">Fremd</a></p>"#
        web.loadHTMLString(BewahrtAnhang.vorbereiten(html, bilder: [:]), baseURL: nil)
        try await geladen(web)
        let text = try await web.evaluateJavaScript("document.body.innerText") as? String
        #expect(text?.contains("Max Muster") == true, "das eigene Dokument lädt")
        #expect(web.navigationDelegate != nil)
        for kennung in ["weg", "fremd"] {
            _ = try? await web.evaluateJavaScript("document.getElementById('\(kennung)').click(); 0")
            try await Task.sleep(for: .milliseconds(800))
            #expect(web.url?.absoluteString == "about:blank", "\(kennung): \(web.url?.absoluteString ?? "-")")
        }
    }

    // MARK: Hilfen

    private func abgeschottet(_ quelle: Zaehler) -> WKWebView {
        let konfig = WKWebViewConfiguration()
        konfig.websiteDataStore = .nonPersistent()
        konfig.defaultWebpagePreferences.allowsContentJavaScript = false
        // Wie in der App: auch das Schema der Basisadresse, sonst lädt WebKit das Dokument gar nicht.
        for schema in [Abschottung.cidSchema, Abschottung.fremdSchema, Abschottung.dokumentSchema] {
            konfig.setURLSchemeHandler(quelle, forURLScheme: schema)
        }
        return WKWebView(frame: CGRect(x: 0, y: 0, width: 360, height: 640), configuration: konfig)
    }

    private func fenster() -> UIWindow? {
        UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows).first
    }

    /// Fertig geladen, samt Bildern. `isLoading` allein taugt nicht: Gleich
    /// nach `loadHTMLString` ist es noch aus. Daher: Das Dokument hat Inhalt,
    /// ist `complete`, und WebKit lädt nichts mehr. (Das Skript läuft, weil
    /// `allowsContentJavaScript` nur Skripte der Seite sperrt, nicht die der App.)
    private func geladen(_ web: WKWebView) async throws {
        let fertig = "document.readyState === 'complete' && document.body !== null && document.body.childElementCount > 0"
        for _ in 0..<200 {
            try await Task.sleep(for: .milliseconds(50))
            if !web.isLoading, (try? await web.evaluateJavaScript(fertig)) as? Bool == true { return }
        }
        Issue.record("WebView lädt nach 10 s noch")
    }

    /// Ein Bild im Fenster (ohne Fenster liefert WebKit ein leeres).
    private func bild(_ html: String) async throws -> UIImage {
        let wurzel = try #require(fenster())
        let web = abgeschottet(Zaehler())
        wurzel.insertSubview(web, at: 0)
        defer { web.removeFromSuperview() }
        web.loadHTMLString(html, baseURL: Abschottung.dokumentAdresse)
        try await geladen(web)
        try await Task.sleep(for: .milliseconds(400))
        return try await web.takeSnapshot(configuration: nil)
    }

    /// Für die Augen: nach `build/bilder/haertung` im Arbeitsbaum auf dem Mac.
    private func ablegen(_ bild: UIImage, _ name: String) {
        guard let heim = ProcessInfo.processInfo.environment["SIMULATOR_HOST_HOME"] else { return }
        let ordner = URL(fileURLWithPath: heim).appending(path: "src/rustymail-ios/apps/ios/build/bilder/haertung")
        try? FileManager.default.createDirectory(at: ordner, withIntermediateDirectories: true)
        try? bild.pngData()?.write(to: ordner.appending(path: "\(name).png"))
    }

    private func ablegen(text: String, _ name: String) {
        guard let heim = ProcessInfo.processInfo.environment["SIMULATOR_HOST_HOME"] else { return }
        let ordner = URL(fileURLWithPath: heim).appending(path: "src/rustymail-ios/apps/ios/build/bilder/haertung")
        try? FileManager.default.createDirectory(at: ordner, withIntermediateDirectories: true)
        try? Data(text.utf8).write(to: ordner.appending(path: "\(name).txt"))
    }

    nonisolated static let newsletter = """
    <!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">
    <html xmlns="http://www.w3.org/1999/xhtml" lang="de"><head><title>Neuigkeiten</title>
    <style type="text/css">body{margin:0;background:#eef1f4;font-family:Georgia,serif}.karte{background:#fff;border:1px solid #c9d2db}
    h1{color:#1f4e79;font-size:26px;margin:0 0 8px}td.zelle{padding:16px}.fuss{color:#667;font-size:12px}</style></head>
    <body><table width="100%" cellpadding="0" cellspacing="0" bgcolor="#eef1f4"><tr><td align="center">
    <table class="karte" width="320" cellpadding="0" cellspacing="0"><tr><td class="zelle"><h1>Herbstausgabe</h1>
    <p>Liebe Leserin, lieber Leser, hier sind die <b>Neuigkeiten</b> des Monats.</p>
    <img src="cid:logo@x" width="80" height="20" alt="Logo" style="display:block;background:#1f4e79"/>
    <p><a href="https://example.org/mehr">Weiterlesen</a></p></td></tr>
    <tr><td class="zelle fuss">Abmelden · Impressum</td></tr></table></td></tr></table></body></html>
    """

    nonisolated static let ohneDoctype = """
    <html><head><style>p{font:15px Helvetica;color:#333;margin:12px}table{border-collapse:collapse}td{border:1px solid #999;padding:4px 10px}</style></head>
    <body><p>Hallo zusammen,</p><table><tr><td>Termin</td><td>Freitag</td></tr><tr><td>Ort</td><td>Saal 2</td></tr></table>
    <p>Gruß<br>Erika</p><img src="cid:a" height="12"></body></html>
    """
}

/// Beantwortet die eigenen Schemata mit einem Pixel und merkt sich, wonach gefragt wurde.
@MainActor
private final class Zaehler: NSObject, WKURLSchemeHandler {
    private(set) var gefragt: [String] = []
    private static let pixel = Data(base64Encoded: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")!

    func webView(_ webView: WKWebView, start urlSchemeTask: any WKURLSchemeTask) {
        guard let adresse = urlSchemeTask.request.url else { return }
        gefragt.append(adresse.absoluteString)
        urlSchemeTask.didReceive(URLResponse(url: adresse, mimeType: "image/png", expectedContentLength: Self.pixel.count, textEncodingName: nil))
        urlSchemeTask.didReceive(Self.pixel)
        urlSchemeTask.didFinish()
    }

    func webView(_ webView: WKWebView, stop urlSchemeTask: any WKURLSchemeTask) {}
}
