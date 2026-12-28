import Foundation
import SwiftUI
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
        let jetzt = Abschottung.vorbereiten(mail, fremdeErlaubt: false)
        // Bisher: dasselbe Dokument (samt umgeschriebener Inline-Bilder), die
        // CSP aber im `<head>` der Mail statt in einem eigenen davor.
        let kopf = Abschottung.kopf(fremdeErlaubt: false)
        let ohneKopf = jetzt.replacingOccurrences(of: kopf, with: "")
        #expect(ohneKopf != jetzt, "unser Kopf steht vorn")
        let bisher = ohneKopf.replacingOccurrences(of: "<head>", with: kopf.replacingOccurrences(of: "</head>", with: ""))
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

    /// Feste 700 Punkte auf einem Telefon mit 390: eingepasst, nicht rechts abgeschnitten (#11624).
    /// Mehrmals: WebKit meldet Grössen verspätet, einmal grün besagt wenig.
    @Test(arguments: 1...5)
    func breiteMailWirdEingepasst(durchgang: Int) async throws {
        let mail = #"<table width="700" cellpadding="0"><tr><td><p style="height:400px;margin:0">links</p></td><td align="right">rechts</td></tr></table>"#
        let (web, hoehe) = try await blatt(mail)
        defer { web.removeFromSuperview() }
        #expect(web.scrollView.contentSize.width <= 391, "\(web.scrollView.contentSize)")
        #expect(web.scrollView.zoomScale < 0.6, "\(web.scrollView.zoomScale)")
        // 400 Punkte der Mail, mit ihr verkleinert.
        #expect(hoehe > 200 && hoehe < 300, "\(hoehe)")
    }

    /// Das Blatt ist so hoch wie die Mail, auch wenn sie so hoch sein will wie das Blatt.
    @Test(arguments: [
        #"<p style="height:900px;margin:0">a</p>"#,
        #"<!DOCTYPE html><html style="height:100%"><head><style>body{height:100% !important}</style></head><body><p style="height:900px;margin:0">a</p></body></html>"#,
        #"<!DOCTYPE html><body><div style="min-height:100vh"><p style="height:850px;margin:0">a</p></div><p style="height:50px;margin:0">b</p></body>"#,
    ])
    func blattIstSoHochWieDieMail(mail: String) async throws {
        let (web, hoehe) = try await blatt(mail)
        defer { web.removeFromSuperview() }
        #expect(hoehe >= 900 && hoehe <= 1000, "\(hoehe)")
        // Und so gross, wie sie gemeint ist: WebKit meldet anfangs 980 Punkte Breite.
        #expect(abs(web.scrollView.zoomScale - 1) < 0.01, "\(web.scrollView.zoomScale)")
    }

    /// Der Weg der App: SwiftUI baut das Blatt, legt es aus und tauscht es, wenn
    /// der Verlauf aufklappt. Jede Fassung muss zu sehen sein, nicht nur die
    /// erste — ein Blatt, das niemand mehr misst, bliebe leer.
    @Test(arguments: 1...5)
    func jedeFassungBekommtIhreHoehe(durchgang: Int) async throws {
        let regeln = try #require(await Sperrliste.holen())
        let wurzel = try #require(fenster())
        let bilder = Mailbilder(quelle: FesteQuelle(attrappe: Attrappe()))
        func ansicht(_ html: String) -> some View {
            ScrollView {
                Originalblatt(html: html, nachrichtId: "n1", bilder: bilder, regeln: regeln, font: .sansSerif, versagt: {}, verweis: { _ in })
            }
        }
        let halter = UIHostingController(rootView: ansicht("<p>leer</p>"))
        halter.view.frame = CGRect(x: 0, y: 0, width: 375, height: 667)
        wurzel.addSubview(halter.view)
        defer { halter.view.removeFromSuperview() }
        let breit = #"<table width="700"><tr><td><p style="height:900px;margin:0">breit</p></td></tr></table>"#
        for (html, soll) in [("<p style=\"height:300px;margin:0\">kurz</p>", 300.0...340.0), (breit, 470.0...520.0), ("<p style=\"height:600px;margin:0\">lang</p>", 600.0...640.0)] {
            halter.rootView = ansicht(html)
            var hoehe = 0.0
            for _ in 0..<40 where !soll.contains(hoehe) {
                try await Task.sleep(for: .milliseconds(50))
                hoehe = Double(bilder.masse["n1"].flatMap { $0.blatt.html == html ? $0.hoehe : nil } ?? 0)
            }
            #expect(soll.contains(hoehe), "\(html.prefix(30)): \(hoehe)")
        }
    }

    /// Fitting a wide mail in happens after its last image. It must not fetch
    /// them again: Until they came a second time, the mail was gone (#2028).
    @Test func fittingInFetchesNoImageTwice() async throws {
        let rules = try #require(await Sperrliste.holen())
        let root = try #require(fenster())
        let mail = #"<table width="700"><tr><td><p style="height:900px;margin:0">breit</p></td></tr></table><img src="https://x.example/a.png">"#
        var asked = 0
        var web: WKWebView?
        var height: CGFloat = 0
        var width: Int?
        let guardian = Blattwache(html: mail, fremdeErlaubt: true, holen: { _ in
            asked += 1
            return nil
        }, gemessen: { newHeight, newWidth in
            (height, width) = (newHeight, newWidth)
            web?.frame.size.height = newHeight
        }, verweis: { _ in })
        let sheet = Mailblatt.webAnsicht(wache: guardian, regeln: rules)
        web = sheet
        sheet.frame = CGRect(x: 0, y: 0, width: 390, height: 1)
        root.insertSubview(sheet, at: 0)
        defer { sheet.removeFromSuperview() }
        guardian.laden(sheet)
        for _ in 0..<100 where width == nil || height < 400 { try await Task.sleep(for: .milliseconds(50)) }
        try await Task.sleep(for: .milliseconds(500))
        #expect((width ?? 0) >= 700 && height > 450 && height < 560, "\(String(describing: width)), \(height)")
        #expect(asked == 1)
        withExtendedLifetime(guardian) {}
    }

    /// A mail is dark only with dark colours of its own; announcing them is not enough (#2028).
    @Test func onlyAMailWithItsOwnDarkVersionGoesDark() {
        for light in ["<p>a</p>", "<style>:root{color-scheme:light dark}</style><p style=\"color:#111\">a</p>"] {
            #expect(Mailblatt.style(for: light) == .light, "\(light)")
        }
        for dark in ["<style>@media (prefers-color-scheme: dark){p{color:#fff}}</style>", "<style>@media(PREFERS-COLOR-SCHEME:dark){}</style>", "<p style=\"color:light-dark(#111,#eee)\">a</p>"] {
            #expect(Mailblatt.style(for: dark) == .unspecified, "\(dark)")
        }
    }

    // MARK: Hilfen

    /// Eine Mail auf einem echten Blatt, das wächst wie in der App.
    private func blatt(_ mail: String) async throws -> (WKWebView, CGFloat) {
        let regeln = try #require(await Sperrliste.holen())
        let wurzel = try #require(fenster())
        var web: WKWebView?
        var zuletzt: CGFloat = 0
        let wache = Blattwache(html: mail, fremdeErlaubt: false, holen: { _ in nil }, gemessen: { neu, _ in
            zuletzt = neu
            web?.frame.size.height = neu
        }, verweis: { _ in })
        let ansicht = Mailblatt.webAnsicht(wache: wache, regeln: regeln)
        web = ansicht
        ansicht.frame = CGRect(x: 0, y: 0, width: 390, height: 1)
        wurzel.insertSubview(ansicht, at: 0)
        wache.laden(ansicht)
        // Bis die Höhe eine halbe Sekunde lang steht; läuft sie weg, fällt es am Ende auf.
        var ruhig = 0
        for _ in 0..<100 where ruhig < 10 {
            let vorher = zuletzt
            try await Task.sleep(for: .milliseconds(50))
            ruhig = zuletzt == vorher && zuletzt > 1 ? ruhig + 1 : 0
        }
        withExtendedLifetime(wache) {}
        return (ansicht, zuletzt)
    }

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
