import PhotosUI
import SwiftUI
import UniformTypeIdentifiers
@preconcurrency import RustyMailKern

/// Bilder für den Text: Was keine Mail zeigen kann (HEIC aus der Kamera),
/// wird JPEG; sehr große Fotos werden auf 2048 Pixel verkleinert. Prüfen,
/// Content-ID und Anzeigegröße macht danach der Kern (`bild_vorbereiten`).
enum Bildvorbereitung {
    static let laengsteSeite: CGFloat = 2048

    static func datei(_ daten: Data, name: String) -> DraftFile {
        if istMailtauglich(daten), let bild = UIImage(data: daten), max(bild.size.width, bild.size.height) * bild.scale <= laengsteSeite {
            return DraftFile(fileName: name, mediaType: nil, content: daten)
        }
        guard let bild = UIImage(data: daten), let jpeg = tauglich(bild) else {
            return DraftFile(fileName: name, mediaType: nil, content: daten)
        }
        let stamm = (name as NSString).deletingPathExtension
        return DraftFile(fileName: (stamm.isEmpty ? T.image : stamm) + ".jpg", mediaType: "image/jpeg", content: jpeg)
    }

    /// Als JPEG, höchstens `laengsteSeite` lang.
    static func tauglich(_ bild: UIImage) -> Data? {
        let pixel = CGSize(width: bild.size.width * bild.scale, height: bild.size.height * bild.scale)
        let faktor = min(1, laengsteSeite / max(pixel.width, pixel.height, 1))
        let ziel = CGSize(width: (pixel.width * faktor).rounded(), height: (pixel.height * faktor).rounded())
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let gezeichnet = UIGraphicsImageRenderer(size: ziel, format: format).image { _ in
            bild.draw(in: CGRect(origin: .zero, size: ziel))
        }
        return gezeichnet.jpegData(compressionQuality: 0.82)
    }

    private static func istMailtauglich(_ daten: Data) -> Bool {
        daten.starts(with: [0x89, 0x50, 0x4E, 0x47]) || daten.starts(with: [0xFF, 0xD8, 0xFF]) || daten.starts(with: [0x47, 0x49, 0x46])
    }
}

/// Was der Editor über sich legt: das Linkfeld, die Bildauswahl (Fotos oder
/// Dateien) und den Hinweis nach dem Einfügen.
struct EditorDialoge: ViewModifier {
    @Bindable var steuerung: EditorSteuerung
    @State private var ziel = ""
    @State private var fotoWahl: PhotosPickerItem?
    @State private var falschesZiel = false

    func body(content: Content) -> some View {
        content
            .alert(
                T.link,
                isPresented: Binding(get: { steuerung.verweisFrage != nil }, set: { if !$0 { steuerung.verweisFrage = nil } })
            ) {
                TextField(T.linkHint, text: $ziel)
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .accessibilityIdentifier("verweisZiel")
                Button(T.setLink) {
                    if let frage = steuerung.verweisFrage, !steuerung.verweisSetzen(frage, ziel: ziel) {
                        falschesZiel = true
                    }
                    steuerung.verweisFrage = nil
                }
                .accessibilityIdentifier("verweisSetzen")
                if steuerung.verweisFrage?.ziel.isEmpty == false {
                    Button(T.removeLink, role: .destructive) {
                        if let frage = steuerung.verweisFrage { steuerung.verweisSetzen(frage, ziel: nil) }
                        steuerung.verweisFrage = nil
                    }
                }
                Button(T.cancel, role: .cancel) { steuerung.verweisFrage = nil }
            } message: {
                Text(T.linkWithoutSelection)
            }
            .onChange(of: steuerung.verweisFrage?.id) { _, _ in 
                ziel = steuerung.verweisFrage.map { $0.suggestion ?? $0.ziel } ?? ""
            }
            .alert(T.linkUnsafe, isPresented: $falschesZiel) {
                Button(T.ok, role: .cancel) {}
            } message: {
                Text(T.linkAllowed)
            }
            .photosPicker(
                isPresented: Binding(get: { steuerung.bildWahl == .fotos }, set: { if !$0 { steuerung.bildWahl = nil } }),
                selection: $fotoWahl,
                matching: .images
            )
            .onChange(of: fotoWahl) { _, wahl in
                guard let wahl else { return }
                fotoWahl = nil
                Task {
                    do {
                        guard let daten = try await wahl.loadTransferable(type: Data.self) else { return }
                        einfuegen(daten, name: T.photo + ".jpg")
                    } catch {
                        steuerung.hinweis = T.photoFailed(error.localizedDescription)
                    }
                }
            }
            .fileImporter(
                isPresented: Binding(get: { steuerung.bildWahl == .datei }, set: { if !$0 { steuerung.bildWahl = nil } }),
                allowedContentTypes: [.png, .jpeg, .gif, .heic, .image]
            ) { ergebnis in
                switch ergebnis {
                case let .success(adresse):
                    let zugriff = adresse.startAccessingSecurityScopedResource()
                    defer { if zugriff { adresse.stopAccessingSecurityScopedResource() } }
                    do {
                        einfuegen(try Data(contentsOf: adresse), name: adresse.lastPathComponent)
                    } catch {
                        steuerung.hinweis = T.fileUnreadableReason(error.localizedDescription)
                    }
                case let .failure(fehler):
                    steuerung.hinweis = fehler.localizedDescription
                }
            }
    }

    private func einfuegen(_ daten: Data, name: String) {
        do {
            steuerung.bildEinfuegen(try prepareImage(file: Bildvorbereitung.datei(daten, name: name)))
        } catch {
            steuerung.hinweis = errorText(error)
        }
    }
}

extension View {
    func editorDialoge(_ steuerung: EditorSteuerung) -> some View {
        modifier(EditorDialoge(steuerung: steuerung))
    }
}
