@preconcurrency import RustyMailKern

/// An error as a sentence for the person. The core has the sentence for each
/// of its errors (`core_error_text`, `assistant_error_text`) in the language
/// the app set at start; the app keeps no table of its own (#11774). What
/// else arrives is an error of the app and is named as such.
func errorText(_ error: any Error) -> String {
    if let error = error as? AssistantError { return assistantErrorText(error: error) }
    if let error = error as? CoreError { return coreErrorText(error: error) }
    return T.unexpectedAppError(String(describing: type(of: error)))
}
