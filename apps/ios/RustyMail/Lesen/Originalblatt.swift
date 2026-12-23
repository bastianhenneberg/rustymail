import SwiftUI
import WebKit
@preconcurrency import RustyMailKern

/// Eine HTML-Mail im Gespräch so, wie der Absender sie gemeint hat: randlos,
/// so hoch wie die Mail. Fremde Bilder erst nach Zustimmung.
struct Originalblatt: View {
    let html: String
    let nachrichtId: String
    let bilder: Mailbilder
    let regeln: WKContentRuleList
    /// For mails that name no font.
    let font: GenericFamily
    /// Der Zeichenprozess stirbt an dieser Mail immer wieder.
    let versagt: () -> Void
    let verweis: (URL) -> Void

    @State private var breite: CGFloat = 0
    @State private var gemessen: Blattmass?
    @State private var abstuerze = 0
    @State private var hatFremdes = false

    /// So oft bekommt eine Mail ein neues Blatt, danach zeigt die App sie schlicht.
    private static let versuche = 3

    private var kennung: Blattkennung {
        Blattkennung(html: html, fremdeErlaubt: bilder.erlaubt.contains(nachrichtId), breite: breite, versuch: abstuerze, font: font)
    }

    var body: some View {
        VStack(spacing: 0) {
            if hatFremdes, !bilder.erlaubt.contains(nachrichtId) {
                Hinweiszeile(
                    text: "Bilder gesperrt: Sie verraten dem Absender, wann du liest.",
                    knopf: "Bilder laden", kennung: "bilderLaden"
                ) { bilder.erlauben(nachrichtId) }
            }
            if breite > 0 {
                let blatt = kennung
                Mailblatt(
                    blatt: blatt,
                    anfang: mass(blatt),
                    regeln: regeln,
                    holen: { [bilder, nachrichtId] in await bilder.holen(nachrichtId, $0) },
                    gemessen: { hoehe, mailbreite in
                        // Ein abgelöstes Blatt hat nichts mehr zu melden.
                        guard blatt == kennung else { return }
                        let mass = Blattmass(blatt: blatt, hoehe: hoehe, mailbreite: mailbreite)
                        bilder.masse[nachrichtId] = mass
                        gemessen = mass
                    },
                    abgestuerzt: {
                        abstuerze += 1
                        if abstuerze >= Self.versuche { versagt() }
                    },
                    verweis: verweis
                )
                .frame(height: mass(blatt).hoehe)
                .id(blatt)
            }
        }
        .frame(maxWidth: .infinity)
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { breite = $0 }
        .onChange(of: html, initial: true) { _, neu in hatFremdes = Abschottung.hatFremdes(neu) }
    }

    /// Ein neues Blatt beginnt flach und wächst mit der Mail.
    private func mass(_ blatt: Blattkennung) -> Blattmass {
        if let gemessen, gemessen.blatt == blatt { return gemessen }
        if let gemerkt = bilder.masse[nachrichtId], gemerkt.blatt == blatt { return gemerkt }
        // Dieselbe Mail, jetzt mit Bildern: Ihre Breite ist schon bekannt.
        let vorher = bilder.masse[nachrichtId].flatMap { $0.blatt.html == html && $0.blatt.breite == breite ? $0.mailbreite : nil }
        return Blattmass(blatt: blatt, hoehe: 1, mailbreite: vorher)
    }
}

/// Über einer Mail, randlos: was fehlt, und ein Knopf, es zu zeigen.
struct Hinweiszeile: View {
    let text: String
    let knopf: String
    let kennung: String
    let tun: () -> Void
    @Environment(\.farben) private var farben

    var body: some View {
        HStack(spacing: 12) {
            Text(text)
                .font(.footnote)
                .foregroundStyle(farben.text)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button(knopf, action: tun)
                .font(.footnote.weight(.medium))
                .accessibilityIdentifier(kennung)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(farben.flaeche)
    }
}
