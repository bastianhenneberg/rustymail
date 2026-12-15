// swift-tools-version: 6.0
// Der Rust-Kern, wie die App ihn sieht: die Bibliothek als XCFramework und die
// Swift-Bindings, die UniFFI daraus erzeugt. Beides legt ../build.sh bei jedem
// Bau neu an (Kern/build, Sources/RustyMailKern) — hier ist nichts von Hand
// geschrieben ausser dieser Datei.
import PackageDescription

let package = Package(
    name: "Kern",
    platforms: [.iOS(.v18)],
    products: [
        .library(name: "RustyMailKern", targets: ["RustyMailKern"]),
    ],
    targets: [
        // libmail_ffi.a samt C-Kopf und module.modulemap (Modul `mail_coreFFI`).
        .binaryTarget(name: "MailFFI", path: "build/MailFFI.xcframework"),
        .target(
            name: "RustyMailKern",
            dependencies: ["MailFFI"],
            path: "Sources/RustyMailKern",
            exclude: ["LIESMICH.md"],
            // Erzeugter Code: Er folgt UniFFIs Fassung, nicht unseren Regeln.
            // Die App selbst baut im Sprachmodus 6.
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [
                // rustls-platform-verifier prüft über Security, getrandom holt
                // dort seinen Zufall; SystemConfiguration und CoreFoundation
                // ziehen Netz- und Zeitkisten unter Apple nach.
                .linkedFramework("Security"),
                .linkedFramework("SystemConfiguration"),
                .linkedFramework("CoreFoundation"),
            ]
        ),
    ]
)
