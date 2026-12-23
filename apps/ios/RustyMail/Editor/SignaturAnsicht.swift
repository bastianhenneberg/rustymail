import SwiftUI
import WebKit
@preconcurrency import RustyMailKern

/// Die HTML-Signatur, so wie sie unter der Mail steht: in einer WebView ohne
/// Netz und ohne Skript, die Bilder aus dem Kern.
struct SignaturAnsicht: UIViewRepresentable {
    let signatur: Signature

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
        web.navigationDelegate = Vorschauwache.gemeinsam
        return web
    }

    func updateUIView(_ web: WKWebView, context: Context) {
        let bilder = Dictionary(signatur.images.map { ($0.contentId, $0.content) }, uniquingKeysWith: { erstes, _ in erstes })
        let text = signatur.textVersion.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
        let html = signatur.html ?? "<pre>\(text)</pre>"
        web.loadHTMLString(BewahrtAnhang.vorbereiten(html, bilder: bilder), baseURL: nil)
    }
}

/// Die Vorschau zeigt nur ihr eigenes Dokument (`about:blank` aus
/// `loadHTMLString`). Ein angetippter Link, eine Weiterleitung, ein Rahmen:
/// alles abgebrochen — sie ist keine Leseansicht und öffnet nichts.
/// `navigationDelegate` hält nur schwach; die Wache hat keinen Zustand, eine
/// für alle Vorschauen genügt.
@MainActor
final class Vorschauwache: NSObject, WKNavigationDelegate {
    static let gemeinsam = Vorschauwache()

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction
    ) async -> WKNavigationActionPolicy {
        let eigenes = navigationAction.navigationType == .other
            && navigationAction.request.url?.absoluteString == "about:blank"
            && navigationAction.targetFrame?.isMainFrame == true
        return eigenes ? .allow : .cancel
    }
}
