import SwiftUI
import WebKit
@preconcurrency import RustyMailKern

/// Eine HTML-Mail so, wie der Absender sie gemeint hat — in einer WebView ohne
/// JavaScript und ohne eigenen Netzzugang (siehe ``Abschottung``).
struct OriginalBildschirm: View {
    let betreff: String
    @State private var modell: OriginalModell
    @State private var regeln: WKContentRuleList?
    @State private var regelFehler: String?
    @State private var verweis: URL?
    @Environment(\.openURL) private var oeffnen

    init(quelle: any KernQuelle, ordnerId: String, threadId: String, nachrichtId: String, betreff: String) {
        self.betreff = betreff
        _modell = State(initialValue: OriginalModell(quelle: quelle, ordnerId: ordnerId, threadId: threadId, nachrichtId: nachrichtId))
    }

    var body: some View {
        VStack(spacing: 0) {
            if modell.hatFremdes, !modell.fremdeErlaubt {
                HStack {
                    Text("Bilder von fremden Servern sind gesperrt. Laden verrät dem Absender, dass die Mail gelesen wurde.")
                        .font(.footnote)
                    Spacer()
                    Button("Bilder laden") { modell.fremdeLaden() }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("bilderLaden")
                }
                .padding()
                .background(.bar)
            }
            if let fehler = regelFehler ?? modell.meldung {
                ContentUnavailableView("Original nicht verfügbar", systemImage: "exclamationmark.triangle", description: Text(fehler))
            } else if let html = modell.html, let regeln {
                Originalblatt(html: html, fremdeErlaubt: modell.fremdeErlaubt, regeln: regeln, holen: { await modell.holen($0) }) { verweis = $0 }
            } else {
                ProgressView().frame(maxHeight: .infinity)
            }
        }
        .navigationTitle(betreff)
        .navigationBarTitleDisplayMode(.inline)
        .confirmationDialog(
            "Verweis öffnen?",
            isPresented: Binding(get: { verweis != nil }, set: { if !$0 { verweis = nil } }),
            presenting: verweis
        ) { adresse in
            Button("Im Browser öffnen") { oeffnen(adresse) }
        } message: { adresse in
            Text(adresse.absoluteString)
        }
        .task {
            // Ohne Regelliste keine WebView: lieber nichts zeigen als ungesperrt.
            do {
                regeln = try await WKContentRuleListStore.default().compileContentRuleList(
                    forIdentifier: "rustymail-original", encodedContentRuleList: Abschottung.regelliste
                )
                if regeln == nil { regelFehler = "Die Sperrliste für das Original fehlt." }
            } catch {
                regelFehler = "Die Sperrliste für das Original ließ sich nicht anlegen: \(error.localizedDescription)"
            }
            await modell.laden()
        }
    }
}

/// Die WebView selbst. Jede Anfrage an ein eigenes Schema beantwortet
/// ``Bildquelle``; jede Navigation wird abgefangen.
private struct Originalblatt: UIViewRepresentable {
    let html: String
    let fremdeErlaubt: Bool
    let regeln: WKContentRuleList
    let holen: (Abschottung.Anfrage) async -> Anhanginhalt?
    let verweis: (URL) -> Void

    func makeCoordinator() -> Bildquelle {
        Bildquelle(holen: holen, verweis: verweis)
    }

    func makeUIView(context: Context) -> WKWebView {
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
            konfig.setURLSchemeHandler(context.coordinator, forURLScheme: schema)
        }
        let ansicht = WKWebView(frame: .zero, configuration: konfig)
        ansicht.navigationDelegate = context.coordinator
        ansicht.allowsLinkPreview = false
        ansicht.accessibilityIdentifier = "original"
        return ansicht
    }

    func updateUIView(_ ansicht: WKWebView, context: Context) {
        let quelle = context.coordinator
        quelle.fremdeErlaubt = fremdeErlaubt
        let dokument = Abschottung.vorbereiten(html, fremdeErlaubt: fremdeErlaubt)
        guard quelle.geladen != dokument else { return }
        quelle.geladen = dokument
        ansicht.loadHTMLString(dokument, baseURL: Abschottung.dokumentAdresse)
    }
}

/// Beantwortet die eigenen Schemata der WebView und fängt jede Navigation ab.
@MainActor
private final class Bildquelle: NSObject, WKURLSchemeHandler, WKNavigationDelegate {
    var fremdeErlaubt = false
    var geladen: String?
    private let holen: (Abschottung.Anfrage) async -> Anhanginhalt?
    private let verweis: (URL) -> Void
    private var laufend: [ObjectIdentifier: Task<Void, Never>] = [:]

    init(holen: @escaping (Abschottung.Anfrage) async -> Anhanginhalt?, verweis: @escaping (URL) -> Void) {
        self.holen = holen
        self.verweis = verweis
    }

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
                headerFields: ["Content-Type": bild.medientyp, "Content-Length": String(bild.inhalt.count)]
            )
            if let antwort { urlSchemeTask.didReceive(antwort) }
            urlSchemeTask.didReceive(bild.inhalt)
            urlSchemeTask.didFinish()
        }
    }

    func webView(_ webView: WKWebView, stop urlSchemeTask: any WKURLSchemeTask) {
        laufend.removeValue(forKey: ObjectIdentifier(urlSchemeTask))?.cancel()
    }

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
