import Foundation
import Security
@preconcurrency import RustyMailKern

/// Der Tresor des Kerns auf iOS: der Schlüsselbund, je Kennung ein Eintrag.
/// Nur auf diesem Gerät und erst nach dem ersten Entsperren lesbar
/// (`AfterFirstUnlockThisDeviceOnly`): Eine Sicherung trägt die Passwörter
/// nicht auf ein anderes Gerät, und der Abgleich im Hintergrund kommt
/// trotzdem an sie heran.
///
/// Der Kern ruft diese Methoden auf seinen eigenen Threads. Er versteht nur
/// `Fehler` — ein anderer Fehler über die Grenze wäre ein Absturz.
final class Schluesselbund: Keyring {
    private let dienst: String

    init(dienst: String) {
        self.dienst = dienst
    }

    func read(id kennung: String) throws -> String? {
        var abfrage = basis(kennung)
        abfrage[kSecReturnData as String] = true
        abfrage[kSecMatchLimit as String] = kSecMatchLimitOne
        var ergebnis: CFTypeRef?
        let status = SecItemCopyMatching(abfrage as CFDictionary, &ergebnis)
        switch status {
        case errSecSuccess:
            guard let daten = ergebnis as? Data, let text = String(data: daten, encoding: .utf8) else {
                throw CoreError.Store(reason: "Zugangsdaten nicht lesbar")
            }
            return text
        case errSecItemNotFound:
            return nil
        default:
            throw speicherfehler("Zugangsdaten nicht lesbar", status)
        }
    }

    func write(id kennung: String, secret geheimnis: String) throws {
        let daten = Data(geheimnis.utf8)
        let aenderung: [String: Any] = [
            kSecValueData as String: daten,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        let status = SecItemUpdate(basis(kennung) as CFDictionary, aenderung as CFDictionary)
        switch status {
        case errSecSuccess:
            return
        case errSecItemNotFound:
            var neu = basis(kennung)
            neu.merge(aenderung) { _, neu in neu }
            let angelegt = SecItemAdd(neu as CFDictionary, nil)
            guard angelegt == errSecSuccess else { throw speicherfehler("Zugangsdaten nicht speicherbar", angelegt) }
        default:
            throw speicherfehler("Zugangsdaten nicht speicherbar", status)
        }
    }

    func delete(id kennung: String) throws {
        let status = SecItemDelete(basis(kennung) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else {
            throw speicherfehler("Zugangsdaten nicht löschbar", status)
        }
    }

    private func basis(_ kennung: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: dienst,
            kSecAttrAccount as String: kennung,
        ]
    }

    /// Der Text des Systems, wenn es einen hat; sonst die Nummer.
    private func speicherfehler(_ was: String, _ status: OSStatus) -> CoreError {
        let text = SecCopyErrorMessageString(status, nil) as String? ?? "Status \(status)"
        return CoreError.Store(reason: "\(was): \(text)")
    }
}
