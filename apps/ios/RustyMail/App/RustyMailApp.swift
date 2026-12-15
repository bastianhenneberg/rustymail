import SwiftUI

@main
struct RustyMailApp: App {
    /// Unter den Unit-Tests startet die App als Gastgeber, aber ohne Kern:
    /// Die Tests bringen ihre Attrappen mit, und ein echter Kern legte im
    /// Simulator eine Datenbank an, die niemand bestellt hat.
    private let unterTests = ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil
        && ProcessInfo.processInfo.environment["RUSTYMAIL_UI_TEST"] == nil

    var body: some Scene {
        WindowGroup {
            if unterTests {
                Text("Tests laufen.")
            } else {
                Hauptansicht()
            }
        }
    }
}
