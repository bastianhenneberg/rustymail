import SwiftUI
import WebKit
@preconcurrency import RustyMailKern

/// Die HTML-Signatur, so wie sie unter der Mail steht: in einer WebView ohne
/// Netz und ohne Skript, die Bilder aus dem Kern.
struct SignaturAnsicht: UIViewRepresentable {
    let signatur: Signatur

    func makeUIView(context: Context) -> WKWebView {
        Self.webAnsicht()
    }

    /// Die WebView der Vorschau, ohne SwiftUI-Kontext — damit sie sich prüfen lässt.
    static func webAnsicht() -> WKWebView {
        let einstellung = WKWebViewConfiguration()
        einstellung.defaultWebpagePreferences.allowsContentJavaScript = false
        einstellung.websiteDataStore = .nonPersistent()
        let web = WKWebView(frame: .zero, configuration: einstellung)
        web.isOpaque = false
        web.backgroundColor = .clear
        web.accessibilityIdentifier = "signaturVorschau"
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {
        let bilder = Dictionary(signatur.bilder.map { ($0.contentId, $0.inhalt) }, uniquingKeysWith: { erstes, _ in erstes })
        let text = signatur.textfassung.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
        let html = signatur.html ?? "<pre>\(text)</pre>"
        web.loadHTMLString(BewahrtAnhang.vorbereiten(html, bilder: bilder), baseURL: nil)
    }
}
