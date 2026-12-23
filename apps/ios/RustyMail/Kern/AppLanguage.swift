import Foundation
@preconcurrency import RustyMailKern

/// German or English: the language the String Catalog was resolved to for
/// this launch. iOS walks the list of preferred languages and takes the first
/// the app has, German if none; the core gets the same answer, so app and core
/// never speak differently (#11774). iOS restarts an app whose language
/// changes, so the start is the only moment to set it.
func appLanguage(_ localizations: [String] = Bundle.main.preferredLocalizations) -> Language {
    localizations.first?.hasPrefix("en") == true ? .english : .german
}
