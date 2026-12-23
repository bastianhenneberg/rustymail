import Foundation
import Testing
import UIKit
@preconcurrency import RustyMailKern
@testable import RustyMail

/// Proofreading, rephrasing and suggested replies in the compose form, with
/// the core's own rules for what is own text.
@MainActor
@Suite("Assistant: writing")
struct WritingAssistantTests {
    let attrappe = Attrappe()

    private func form(formatted: Bool = true, suggested: SuggestedReply? = nil) async -> SchreibenModell {
        await attrappe.aendern {
            $0.assistantSource = .anthropic(model: "claude-sonnet-5-5")
            $0.vorlage = ComposeTemplate(
                accountId: "k", kind: .reply, draftId: "e1", signature: "-- \nAnna", htmlSignature: false, formatted: formatted,
                referenceLocalId: "n1", to: [Address(name: "Bob", address: "b@x.example")], cc: [], subject: "Re: Hallo",
                quote: Quote(
                    from: Address(name: "Bob", address: "b@x.example"), to: [], cc: [], subject: "Hallo", sentAt: 0, text: "> Wircklich?",
                    document: composeDocumentFromHtml(html: "<p>Wircklich?</p>")
                ),
                attachments: []
            )
        }
        let form = SchreibenModell(
            quelle: FesteQuelle(attrappe: attrappe),
            auftrag: .vorlage(kontoId: "k", art: .reply, bezugNachrichtId: "n1", suggested: suggested),
            pause: .milliseconds(10)
        )
        await form.laden()
        return form
    }

    private func write(_ text: String, _ form: SchreibenModell) {
        if form.formatiert {
            form.editor.insertAtTop(composeDocumentFromText(text: text))
        } else {
            form.aendern { $0.text = text + $0.text }
        }
    }

    private func text(_ form: SchreibenModell) -> String {
        composeDocumentToText(document: form.document())
    }

    private func nothingSent() async {
        #expect(await !attrappe.aufrufe.contains("entwurfSenden"))
    }

    @Test(arguments: [true, false])
    func aCorrectionIsAPreviewUntilItIsAdopted(formatted: Bool) async {
        let form = await form(formatted: formatted)
        write("Das ist wircklich gut", form)
        let before = text(form)
        await attrappe.aendern { $0.revise = { $0.replacingOccurrences(of: "wircklich", with: "wirklich") } }
        let writing = WritingAssistant(quelle: FesteQuelle(attrappe: attrappe), draft: form)
        await writing.proofread()?.value
        #expect(await attrappe.sentTexts == ["k: Das ist wircklich gut"], "signature and quote stay here")
        guard case let .preview(preview)? = writing.panel else {
            Issue.record("\(String(describing: writing.panel))")
            return
        }
        #expect(preview.new == "Das ist wirklich gut")
        #expect(preview.origin == "von Claude")
        #expect(!preview.rephrased)
        #expect(text(form) == before)

        writing.adopt()
        #expect(writing.panel == nil)
        #expect(text(form) == before.replacingOccurrences(of: "ist wircklich", with: "ist wirklich"))
        #expect(form.revision != nil)
        form.undoRevision()
        #expect(text(form) == before)
        #expect(form.revision == nil)
        await nothingSent()
    }

    @Test func discardingChangesNothing() async {
        let form = await form()
        write("Hallo Bob", form)
        let before = form.document()
        await attrappe.aendern { $0.revise = { _ in "Hi" } }
        let writing = WritingAssistant(quelle: FesteQuelle(attrappe: attrappe), draft: form)
        await writing.rephrase(.shorter)?.value
        #expect(await attrappe.sentTexts == ["k shorter: Hallo Bob"])
        writing.close()
        writing.adopt()
        #expect(form.document() == before)
        await nothingSent()
    }

    /// The text changed under the preview: nothing is put in, and it says so.
    @Test func aChangedTextIsLeftAlone() async {
        let form = await form()
        write("Hallo Bob", form)
        await attrappe.aendern { $0.revise = { _ in "Hi Bob" } }
        let writing = WritingAssistant(quelle: FesteQuelle(attrappe: attrappe), draft: form)
        await writing.rephrase(.shorter)?.value
        write("Ganz anders. ", form)
        let changed = form.document()
        writing.adopt()
        #expect(form.document() == changed)
        #expect(writing.panel == .note("Der Text hat sich seit der Anfrage geändert. Es wurde nichts eingesetzt."))
    }

    @Test func plainSentencesForNothingToDo() async {
        let form = await form()
        let writing = WritingAssistant(quelle: FesteQuelle(attrappe: attrappe), draft: form)
        #expect(writing.proofread() == nil)
        #expect(writing.panel == .note("Es gibt noch keinen eigenen Text."))
        write("Hallo Bob", form)
        await writing.proofread()?.value
        #expect(writing.panel == .note("Keine Fehler gefunden."))
        await writing.rephrase(.clearer)?.value
        #expect(writing.panel == .note("Der Text ist gleich geblieben."))
        // Only the quote selected: the assistant does not touch it.
        let quote = (form.editor.text.string as NSString).range(of: "Wircklich?")
        form.editor.auswahl = quote
        #expect(writing.proofread() == nil)
        #expect(writing.panel == .note("Markiert ist nur Zitat oder Signatur. Der Assistent ändert nur deinen eigenen Text."))
        #expect(await attrappe.sentTexts.count == 2)
    }

    @Test func errorsReadAsSentencesAboutTheOwnText() async {
        let form = await form()
        write("Hallo Bob", form)
        let writing = WritingAssistant(quelle: FesteQuelle(attrappe: attrappe), draft: form)
        await attrappe.aendern { $0.assistantFailure = .TooLong(chars: 1200, limit: 800) }
        await writing.proofread()?.value
        guard case let .trouble(.failed(sentence, settings))? = writing.panel else {
            Issue.record("\(String(describing: writing.panel))")
            return
        }
        #expect(sentence.hasPrefix("Der Text ist zu lang für den Assistenten (Zeichen: "))
        #expect(!settings)
        await attrappe.aendern { $0.assistantFailure = .NoConsent(accountId: "k") }
        await writing.proofread()?.value
        #expect(writing.panel == .trouble(.hint("Der Assistent ist für dieses Konto nicht eingeschaltet. Es wurde nichts verschickt.")))
    }

    @Test func withoutASourceThereAreNoButtons() async {
        let form = await form()
        let writing = WritingAssistant(quelle: FesteQuelle(attrappe: attrappe), draft: form)
        await writing.refresh()
        #expect(writing.available)
        await attrappe.aendern { $0.assistantSource = .off }
        await writing.refresh()
        #expect(!writing.available)
    }

    /// Above signature and quote, saved as a draft; one step takes it out again.
    @Test(arguments: [true, false])
    func aSuggestedReplyBecomesADraft(formatted: Bool) async {
        let reply = SuggestedReply(text: "Hallo Bob,\ngern am [Datum].", origin: "von Claude", answered: "n1")
        let form = await form(formatted: formatted, suggested: reply)
        #expect(form.suggestedBy == "von Claude")
        #expect(form.gaps == ["[Datum]"])
        await bisRuhig()
        let saved = await attrappe.gespeichert.last?.inhalt.text ?? ""
        #expect(saved.hasPrefix("Hallo Bob,\ngern am [Datum]."), "\(saved)")
        // The text of a formatted mail has no blanks at the end of a line.
        #expect(saved.contains(formatted ? "\n--\nAnna" : "\n-- \nAnna"))
        if formatted {
            form.editor.zurueck()
            #expect(!text(form).contains("Hallo Bob"))
            #expect(form.gaps.isEmpty)
        }
        await nothingSent()
    }

    /// The core counts blocks and UTF-16 units; a kept table is a block of its own.
    @Test func theSelectionAsTheCoreCountsIt() {
        let editor = EditorSteuerung()
        editor.laden(composeDocumentFromHtml(html: "<p>Oben</p><table><tr><td>T</td></tr></table><p>Eins</p><p>Zwei</p>"), bilder: [:])
        #expect(editor.selection() == nil)
        let blocks = editor.dokument().blocks
        #expect(Abbildung.blockRanges(editor.text).count == blocks.count)
        let string = editor.text.string as NSString
        let from = string.range(of: "ns").location
        editor.auswahl = NSRange(location: from, length: NSMaxRange(string.range(of: "Zw")) - from)
        func index(_ text: String) -> UInt32 {
            UInt32(blocks.firstIndex { $0.runs.first?.text == text } ?? 99)
        }
        #expect(editor.selection() == DocumentRange(fromBlock: index("Eins"), from: 2, untilBlock: index("Zwei"), until: 2))
    }

    /// Marked in the text, but unknown to what is saved.
    @Test func gapsAreMarkedAndGoWhenFilled() {
        let editor = EditorSteuerung()
        let document = composeDocumentFromText(text: "Hallo\nam [Datum] in [Ort]")
        editor.laden(document, bilder: [:])
        #expect(editor.gaps == ["[Datum]", "[Ort]"])
        let gap = (editor.text.string as NSString).range(of: "[Datum]")
        #expect(editor.text.attribute(.backgroundColor, at: gap.location, effectiveRange: nil) is UIColor)
        #expect(editor.text.attribute(.backgroundColor, at: gap.location - 1, effectiveRange: nil) == nil)
        #expect(editor.dokument() == document)
        editor.revise(composeDocumentFromText(text: "Hallo\nam Montag in Kassel"))
        #expect(editor.gaps.isEmpty)
        editor.zurueck()
        #expect(editor.dokument() == document)
        #expect(editor.gaps.count == 2)
    }

    @Test func plainTextChangesOnlyInTheRevisedLines() {
        let text = "Halo  \n[Datum]\n\n> Zitat [Ort]"
        var document = composeDocumentFromText(text: text)
        document.blocks[0].runs[0].text = "Hallo"
        #expect(revisedPlainText(text, document) == "Hallo\n[Datum]\n\n> Zitat [Ort]")
        #expect(plainGaps(text) == ["[Datum]"])
    }

    @Test func removedAndAddedDifferByMoreThanColour() {
        let shown = compared([DiffPiece(kind: .removed, text: "alt"), DiffPiece(kind: .added, text: "neu")], removed: .red, added: .green)
        #expect(shown.runs.map { $0.strikethroughStyle != nil } == [true, false, false])
        #expect(shown.runs.map { $0.underlineStyle != nil } == [false, false, true])
    }

    /// Stuck together, iOS hyphenates the two words as one (#11862).
    @Test func aLineCanBreakBetweenOldAndNewWithoutAHyphen() {
        let shown = compared(textDiff(old: "Der Preis past gut", new: "Der Preis passt gut"), removed: .red, added: .green)
        #expect(String(shown.characters) == "Der Preis past\u{200B}passt gut")
        let struck = shown.runs.filter { $0.strikethroughStyle != nil }.map { String(shown[$0.range].characters) }
        #expect(struck == ["past"])
    }
}
