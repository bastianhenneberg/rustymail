import SwiftUI
import WebKit
@preconcurrency import RustyMailKern

/// Was ein Blatt zeigt. Ändert sich etwas davon, kommt ein neues Blatt: Ein
/// altes behielte seine Höhe, auch wenn die Mail jetzt kürzer ist.
struct Blattkennung: Hashable {
    let html: String
    let fremdeErlaubt: Bool
    let breite: CGFloat
    /// Steigt, wenn der Zeichenprozess starb.
    var versuch = 0
    /// The font for a mail that names none; another one is another sheet.
    var font: GenericFamily = .sansSerif
}

/// Wie hoch ein bestimmtes Blatt geworden ist.
struct Blattmass: Equatable {
    let blatt: Blattkennung
    let hoehe: CGFloat
    /// Wie breit die Mail ist, wenn sie breiter ist als das Blatt.
    var mailbreite: Int?
}

/// Die WebView einer Mail: ohne JavaScript und ohne eigenen Netzzugang (siehe
/// ``Abschottung``). Sie bleibt hell, ausser die Mail bringt selbst eine dunkle
/// Fassung mit (`prefers-color-scheme`) — wie auf dem Desktop.
struct Mailblatt: UIViewRepresentable {
    let blatt: Blattkennung
    let anfang: Blattmass
    let regeln: WKContentRuleList
    let holen: (Abschottung.Anfrage) async -> AttachmentContent?
    let gemessen: (CGFloat, Int?) -> Void
    let abgestuerzt: () -> Void
    let verweis: (URL) -> Void

    func makeCoordinator() -> Blattwache {
        Blattwache(
            html: blatt.html, fremdeErlaubt: blatt.fremdeErlaubt, font: blatt.font, anfangshoehe: anfang.hoehe, mailbreite: anfang.mailbreite,
            holen: holen, gemessen: gemessen, abgestuerzt: abgestuerzt, verweis: verweis
        )
    }

    func makeUIView(context: Context) -> WKWebView {
        let ansicht = Self.webAnsicht(wache: context.coordinator, regeln: regeln)
        context.coordinator.laden(ansicht)
        return ansicht
    }

    /// Nichts nachzuziehen: Ein anderer Inhalt ist ein anderes Blatt (``Blattkennung``).
    func updateUIView(_ ansicht: WKWebView, context: Context) {}

    /// Die WebView ohne SwiftUI-Kontext — damit sie sich prüfen lässt.
    static func webAnsicht(wache: Blattwache, regeln: WKContentRuleList) -> WKWebView {
        let konfig = WKWebViewConfiguration()
        konfig.websiteDataStore = .nonPersistent()
        konfig.defaultWebpagePreferences.allowsContentJavaScript = false
        konfig.preferences.javaScriptCanOpenWindowsAutomatically = false
        // Auch die Betrugswarnung fragt einen Dienst im Netz.
        konfig.preferences.isFraudulentWebsiteWarningEnabled = false
        konfig.dataDetectorTypes = []
        konfig.allowsInlineMediaPlayback = false
        konfig.mediaTypesRequiringUserActionForPlayback = .all
        konfig.userContentController.add(regeln)
        for schema in [Abschottung.cidSchema, Abschottung.fremdSchema, Abschottung.dokumentSchema] {
            konfig.setURLSchemeHandler(wache, forURLScheme: schema)
        }
        let ansicht = WKWebView(frame: .zero, configuration: konfig)
        ansicht.navigationDelegate = wache
        ansicht.allowsLinkPreview = false
        ansicht.accessibilityIdentifier = "original"
        // Das Blatt ist so hoch wie die Mail: Senkrecht rollt das Gespräch. Das
        // Rollen bleibt trotzdem an, damit man nach dem Vergrössern quer schieben kann.
        let rolle = ansicht.scrollView
        rolle.bounces = false
        rolle.alwaysBounceVertical = false
        rolle.showsVerticalScrollIndicator = false
        rolle.scrollsToTop = false
        // Sonst rechnete WebKit die Leisten der App in die Höhe der Mail ein.
        rolle.contentInsetAdjustmentBehavior = .never
        wache.beobachten(ansicht)
        return ansicht
    }
}

/// Beantwortet die eigenen Schemata der WebView, fängt jede Navigation ab und
/// misst, wie hoch die Mail ist.
@MainActor
final class Blattwache: NSObject, WKURLSchemeHandler, WKNavigationDelegate {
    private let html: String
    private let fremdeErlaubt: Bool
    private let font: GenericFamily
    private let holen: (Abschottung.Anfrage) async -> AttachmentContent?
    private let gemessen: (CGFloat, Int?) -> Void
    private let abgestuerzt: () -> Void
    private let verweis: (URL) -> Void
    private var laufend: [ObjectIdentifier: Task<Void, Never>] = [:]
    private var mass: Blatthoehe
    private var mailbreite: Int?
    private var beobachtung: NSKeyValueObservation?
    /// Die Mail liess sich nicht einpassen: Dann zählt auch, was übersteht.
    private var laeuftUeber = false
    private var breitePruefen: Task<Void, Never>?
    private var verbreitert = 0
    /// So oft darf eine Mail breiter werden als gedacht, etwa durch späte Bilder.
    private static let verbreiterungen = 3
    /// Darüber wäre ohnehin nichts mehr zu lesen.
    private static let breitestes = 4000

    init(
        html: String,
        fremdeErlaubt: Bool,
        font: GenericFamily = .sansSerif,
        anfangshoehe: CGFloat = 1,
        mailbreite: Int? = nil,
        holen: @escaping (Abschottung.Anfrage) async -> AttachmentContent?,
        gemessen: @escaping (CGFloat, Int?) -> Void,
        abgestuerzt: @escaping () -> Void = {},
        verweis: @escaping (URL) -> Void
    ) {
        self.html = html
        self.fremdeErlaubt = fremdeErlaubt
        self.font = font
        self.mailbreite = mailbreite
        self.holen = holen
        self.gemessen = gemessen
        self.abgestuerzt = abgestuerzt
        self.verweis = verweis
        mass = Blatthoehe(anfangshoehe)
    }

    func laden(_ ansicht: WKWebView) {
        let dokument = Abschottung.vorbereiten(html, fremdeErlaubt: fremdeErlaubt, breite: mailbreite, font: font)
        ansicht.loadHTMLString(dokument, baseURL: Abschottung.dokumentAdresse)
    }

    // MARK: Höhe und Breite

    func beobachten(_ ansicht: WKWebView) {
        beobachtung = ansicht.scrollView.observe(\.contentSize) { [weak self, weak ansicht] _, _ in
            // UIKit ändert die Grösse auf dem Hauptthread.
            MainActor.assumeIsolated {
                guard let ansicht else { return }
                self?.messen(ansicht)
            }
        }
    }

    private func messen(_ ansicht: WKWebView) {
        let rolle = ansicht.scrollView
        // Vergrössert jemand die Mail, wächst nur ihr Bild, nicht das Blatt.
        guard rolle.zoomScale <= rolle.minimumZoomScale * 1.01 else { return }
        // Breiter als das Blatt: entweder noch nicht eingepasst oder veraltet —
        // die Grösse kommt einen Moment nach dem Dokument. Beides wäre zu hoch.
        guard laeuftUeber || rolle.contentSize.width <= ansicht.bounds.width + 1 else { return }
        guard mass.gemessen(rolle.contentSize.height) else { return }
        let (hoehe, breite) = (mass.hoehe, mailbreite)
        // Nicht mitten im Auslegen: SwiftUI nähme die Änderung dort nicht an.
        Task { gemessen(hoehe, breite) }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        breitePruefen = Task { [weak self, weak webView] in
            guard let webView else { return }
            let breite = await Self.mailbreite(webView)
            guard let self, !Task.isCancelled else { return }
            let zuBreit = breite.map { $0 > max(Int(webView.bounds.width) + 1, self.mailbreite ?? 0) }
            if let breite, zuBreit == true, self.verbreitert < Self.verbreiterungen {
                await self.breiterLaden(webView, breite)
                return
            }
            // Ohne Antwort lieber zu hoch als gar nicht zu sehen.
            self.laeuftUeber = zuBreit != false
            self.mass.fertig()
            self.messen(webView)
        }
    }

    /// Wie breit das Dokument ist, von ihm selbst: `contentSize` meldet anfangs
    /// 980 Punkte, bevor WebKit das `viewport` kennt. Die Zeile läuft in der
    /// eigenen Welt der App; Skripte der Mail bleiben aus.
    private static func mailbreite(_ ansicht: WKWebView) async -> Int? {
        let wert = try? await ansicht.callAsyncJavaScript("return document.documentElement.scrollWidth", contentWorld: .defaultClient)
        return (wert as? NSNumber).map { min($0.intValue, breitestes) }
    }

    /// Die Mail läuft rechts über: noch einmal, in ihrer eigenen Breite — dann
    /// verkleinert WebKit sie auf die des Blatts, samt ihrer Höhe.
    private func breiterLaden(_ ansicht: WKWebView, _ breite: Int) async {
        verbreitert += 1
        mailbreite = breite
        mass = Blatthoehe()
        gemessen(1, breite)
        // WebKit meldet nie weniger, als das Blatt hoch ist: erst schrumpfen lassen.
        for _ in 0..<20 where ansicht.bounds.height > 2 {
            try? await Task.sleep(for: .milliseconds(10))
        }
        laden(ansicht)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        abgestuerzt()
    }

    // MARK: Bilder

    func webView(_ webView: WKWebView, start urlSchemeTask: any WKURLSchemeTask) {
        let anfrage = urlSchemeTask.request.url.map { Abschottung.deuten($0, fremdeErlaubt: fremdeErlaubt) } ?? .abgelehnt
        let schluessel = ObjectIdentifier(urlSchemeTask)
        laufend[schluessel] = Task { [weak self] in
            let bild = await self?.holen(anfrage)
            // Inzwischen abgebrochen: WebKit will dann nichts mehr hören.
            guard let self, self.laufend.removeValue(forKey: schluessel) != nil else { return }
            guard let bild, let adresse = urlSchemeTask.request.url else {
                urlSchemeTask.didFailWithError(URLError(.resourceUnavailable))
                return
            }
            let antwort = HTTPURLResponse(
                url: adresse, statusCode: 200, httpVersion: "HTTP/1.1",
                headerFields: ["Content-Type": bild.mediaType, "Content-Length": String(bild.content.count)]
            )
            if let antwort { urlSchemeTask.didReceive(antwort) }
            urlSchemeTask.didReceive(bild.content)
            urlSchemeTask.didFinish()
        }
    }

    func webView(_ webView: WKWebView, stop urlSchemeTask: any WKURLSchemeTask) {
        laufend.removeValue(forKey: ObjectIdentifier(urlSchemeTask))?.cancel()
    }

    // MARK: Verweise

    /// Nur das eigene Dokument wird geladen. Ein angetippter Verweis geht an
    /// den Bildschirm, der fragt, bevor er ihn im Browser öffnet.
    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
        let adresse = navigationAction.request.url
        if navigationAction.navigationType == .linkActivated {
            if let adresse, ["http", "https", "mailto"].contains(adresse.scheme?.lowercased() ?? "") {
                verweis(adresse)
            }
            return .cancel
        }
        let eigenes = adresse?.scheme == Abschottung.dokumentSchema || adresse?.scheme == "about"
        return navigationAction.targetFrame?.isMainFrame == true && eigenes ? .allow : .cancel
    }
}

/// Die Regelliste für alle Blätter, einmal übersetzt. Ohne sie keine WebView:
/// lieber die schlichte Ansicht als ungesperrt.
@MainActor
enum Sperrliste {
    private static var fertig: WKContentRuleList?

    static func holen() async -> WKContentRuleList? {
        if let fertig { return fertig }
        fertig = try? await WKContentRuleListStore.default().compileContentRuleList(
            forIdentifier: "rustymail-original", encodedContentRuleList: Abschottung.regelliste
        )
        return fertig
    }
}
