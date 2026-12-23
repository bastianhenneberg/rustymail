package de.rustymail.app.kern

import de.rustymail.kern.Anbieter
import de.rustymail.kern.Angemeldet
import de.rustymail.kern.AnhangAnsicht
import de.rustymail.kern.Anhanginhalt
import de.rustymail.kern.Assistentlage
import de.rustymail.kern.Assistentquelle
import de.rustymail.kern.Beobachtung
import de.rustymail.kern.Bild
import de.rustymail.kern.Bilderstand
import de.rustymail.kern.Browseranmeldung
import de.rustymail.kern.Datei
import de.rustymail.kern.Entwurf
import de.rustymail.kern.Entwurfsinhalt
import de.rustymail.kern.Gesundheit
import de.rustymail.kern.KernInterface
import de.rustymail.kern.KontoAnsicht
import de.rustymail.kern.Kontoaenderung
import de.rustymail.kern.Kontoeinstellungen
import de.rustymail.kern.Kontoentwurf
import de.rustymail.kern.Listenfilter
import de.rustymail.kern.Nachgeholt
import de.rustymail.kern.NachrichtAnsicht
import de.rustymail.kern.Ollamaangabe
import de.rustymail.kern.OrdnerAnsicht
import de.rustymail.kern.Ordnerrolle
import de.rustymail.kern.Ordnervorschlag
import de.rustymail.kern.Schreibart
import de.rustymail.kern.Schreibdokument
import de.rustymail.kern.Schreibvorlage
import de.rustymail.kern.Sendeauftrag
import de.rustymail.kern.Signatur
import de.rustymail.kern.Signaturart
import de.rustymail.kern.Sortierung
import de.rustymail.kern.Suchergebnis
import de.rustymail.kern.ThreadSeite
import de.rustymail.kern.ThreadZeile
import de.rustymail.kern.Verschiebung
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.withContext

/**
 * Der Kern, aber nie auf dem Hauptthread.
 *
 * UniFFI treibt die Zukunft eines `suspend`-Aufrufs auf dem Thread, der ihn
 * ruft: Ohne das hier läuft alles, was der Kern zwischen zwei Wartepunkten
 * tut, auf dem Hauptthread — SQLite, und vor allem der Zertifikatsprüfer.
 * Dessen Java-Hälfte holt für Let's-Encrypt-Ketten die Sperrliste aus dem
 * Netz, Android verbietet das auf dem Hauptthread
 * (`NetworkOnMainThreadException`), und jede TLS-Verbindung zu einem echten
 * Server scheitert mit „failed to call native verifier“ (#1858).
 *
 * Bewusst ausgeschrieben statt erzeugt: Eine neue Kernfunktion kompiliert erst,
 * wenn sie hier steht — vergessen kann sie niemand.
 */
@Suppress("TooManyFunctions")
class HintergrundKern(
    private val kern: KernInterface,
    private val io: CoroutineDispatcher,
) : KernInterface {
    private suspend fun <T> auf(aufruf: suspend KernInterface.() -> T): T = withContext(io) { kern.aufruf() }

    override suspend fun anmeldungAbschliessen(rueckkehr: String): Angemeldet = auf { anmeldungAbschliessen(rueckkehr) }

    override suspend fun anmeldungBeginnen(
        anbieter: Anbieter,
        umleitung: String,
        kontoId: String?,
    ): Browseranmeldung = auf { anmeldungBeginnen(anbieter, umleitung, kontoId) }

    override suspend fun entwuerfe(ordnerId: String): List<ThreadZeile> = auf { entwuerfe(ordnerId) }

    override suspend fun entwuerfeAbgleichen(kontoId: String) = auf { entwuerfeAbgleichen(kontoId) }

    override suspend fun entwurfAnhaengen(
        entwurfId: String,
        dateien: List<Datei>,
    ): List<AnhangAnsicht> = auf { entwurfAnhaengen(entwurfId, dateien) }

    override suspend fun entwurfBilderAblegen(
        entwurfId: String,
        bilder: List<Bild>,
    ) = auf { entwurfBilderAblegen(entwurfId, bilder) }

    override suspend fun entwurfAnhangEntfernen(
        entwurfId: String,
        anhangId: String,
    ): List<AnhangAnsicht> = auf { entwurfAnhangEntfernen(entwurfId, anhangId) }

    override suspend fun entwurfOeffnen(
        ordnerId: String,
        schluessel: String,
    ): Entwurf = auf { entwurfOeffnen(ordnerId, schluessel) }

    override suspend fun entwurfSpeichern(
        entwurfId: String,
        stand: Long,
        inhalt: Entwurfsinhalt,
    ): List<AnhangAnsicht> = auf { entwurfSpeichern(entwurfId, stand, inhalt) }

    override suspend fun entwurfVerwerfen(entwurfId: String) = auf { entwurfVerwerfen(entwurfId) }

    override suspend fun signaturSetzen(
        kontoId: String,
        signatur: String?,
    ) = auf { signaturSetzen(kontoId, signatur) }

    override suspend fun signatur(kontoId: String): Signatur = auf { signatur(kontoId) }

    override suspend fun signaturArtSetzen(
        kontoId: String,
        art: Signaturart,
    ): Signatur = auf { signaturArtSetzen(kontoId, art) }

    override suspend fun htmlSignaturSetzen(
        kontoId: String,
        html: String,
    ): Signatur = auf { htmlSignaturSetzen(kontoId, html) }

    override suspend fun signaturBildEinfuegen(
        kontoId: String,
        datei: Datei,
    ): Signatur = auf { signaturBildEinfuegen(kontoId, datei) }

    override suspend fun signaturDokumentSetzen(
        kontoId: String,
        dokument: Schreibdokument,
        bilder: List<Bild>,
    ): Signatur = auf { signaturDokumentSetzen(kontoId, dokument, bilder) }

    override suspend fun schreibweise(kontoId: String): Boolean = auf { schreibweise(kontoId) }

    override suspend fun schreibweiseSetzen(
        kontoId: String,
        formatiert: Boolean,
    ) = auf { schreibweiseSetzen(kontoId, formatiert) }

    override suspend fun signaturBilderUebernehmen(kontoId: String): Signatur =
        auf { signaturBilderUebernehmen(kontoId) }

    override suspend fun abgleichen(ordnerId: String) = auf { abgleichen(ordnerId) }

    override suspend fun anhang(anhangId: String): Anhanginhalt = auf { anhang(anhangId) }

    override suspend fun antworten(
        ordnerId: String,
        threadId: String,
        text: String,
    ) = auf { antworten(ordnerId, threadId, text) }

    override suspend fun archivieren(
        ordnerId: String,
        threadId: String,
    ) = auf { archivieren(ordnerId, threadId) }

    override suspend fun beobachten(kontoId: String): Beobachtung = auf { beobachten(kontoId) }

    override suspend fun entwurfPruefen(
        entwurf: Kontoentwurf,
        kontoId: String?,
    ): Gesundheit = auf { entwurfPruefen(entwurf, kontoId) }

    override suspend fun fremdesBild(adresse: String): Anhanginhalt = auf { fremdesBild(adresse) }

    override suspend fun bilderstand(nachrichtIds: List<String>): List<Bilderstand> = auf { bilderstand(nachrichtIds) }

    override suspend fun bilderfreigabeSetzen(absender: String) = auf { bilderfreigabeSetzen(absender) }

    override suspend fun bilderfreigabeEntfernen(absender: String) = auf { bilderfreigabeEntfernen(absender) }

    override suspend fun bilderfreigaben(): List<String> = auf { bilderfreigaben() }

    override suspend fun gelesenSetzen(
        ordnerId: String,
        threadId: String,
        gelesen: Boolean,
    ) = auf { gelesenSetzen(ordnerId, threadId, gelesen) }

    override suspend fun gespraech(
        ordnerId: String,
        threadId: String,
    ): List<NachrichtAnsicht> = auf { gespraech(ordnerId, threadId) }

    override suspend fun gesendetAbgleichen(kontoId: String): Boolean = auf { gesendetAbgleichen(kontoId) }

    override suspend fun inlineBild(
        nachrichtId: String,
        contentId: String,
    ): Anhanginhalt = auf { inlineBild(nachrichtId, contentId) }

    override suspend fun konten(): List<KontoAnsicht> = auf { konten() }

    override suspend fun kontoAnlegen(entwurf: Kontoentwurf): String = auf { kontoAnlegen(entwurf) }

    override suspend fun kontoBearbeiten(
        kontoId: String,
        aenderung: Kontoaenderung,
    ) = auf { kontoBearbeiten(kontoId, aenderung) }

    override suspend fun kontoEinstellungen(kontoId: String): Kontoeinstellungen = auf { kontoEinstellungen(kontoId) }

    override suspend fun kontoEntfernen(kontoId: String) = auf { kontoEntfernen(kontoId) }

    override suspend fun loeschen(
        ordnerId: String,
        threadId: String,
    ) = auf { loeschen(ordnerId, threadId) }

    override suspend fun markieren(
        ordnerId: String,
        threadId: String,
        markiert: Boolean,
    ) = auf { markieren(ordnerId, threadId, markiert) }

    override suspend fun nachricht(nachrichtId: String): NachrichtAnsicht = auf { nachricht(nachrichtId) }

    override suspend fun nachrichtenGelesenSetzen(
        ordnerId: String,
        threadId: String,
        nachrichtIds: List<String>,
        gelesen: Boolean,
    ) = auf { nachrichtenGelesenSetzen(ordnerId, threadId, nachrichtIds, gelesen) }

    override suspend fun offeneAuftraege(kontoId: String): UInt = auf { offeneAuftraege(kontoId) }

    override suspend fun ordner(kontoId: String): List<OrdnerAnsicht> = auf { ordner(kontoId) }

    override suspend fun schreibvorlage(
        kontoId: String,
        art: Schreibart,
        bezugNachrichtId: String?,
    ): Schreibvorlage = auf { schreibvorlage(kontoId, art, bezugNachrichtId) }

    override suspend fun senden(auftrag: Sendeauftrag) = auf { senden(auftrag) }

    override suspend fun sucheNachtragen(anzahl: UInt): UInt = auf { sucheNachtragen(anzahl) }

    override suspend fun suchen(
        kontoId: String,
        abfrage: String,
        anzahl: UInt,
    ): Suchergebnis = auf { suchen(kontoId, abfrage, anzahl) }

    override suspend fun suchenAufServer(
        kontoId: String,
        abfrage: String,
        anzahl: UInt,
    ): Suchergebnis = auf { suchenAufServer(kontoId, abfrage, anzahl) }

    override suspend fun threads(
        ordnerId: String,
        marke: String?,
        anzahl: UInt,
    ): ThreadSeite = auf { threads(ordnerId, marke, anzahl) }

    override suspend fun gespraechsliste(
        ordnerId: String,
        filter: Listenfilter,
        marke: String?,
        anzahl: UInt,
        behalten: String?,
    ): ThreadSeite = auf { gespraechsliste(ordnerId, filter, marke, anzahl, behalten) }

    override suspend fun aeltereNachholen(ordnerId: String): Nachgeholt = auf { aeltereNachholen(ordnerId) }

    override suspend fun sortierung(ordnerId: String): Sortierung = auf { sortierung(ordnerId) }

    override suspend fun sortierungSetzen(
        ordnerId: String,
        sortierung: Sortierung,
    ) = auf { sortierungSetzen(ordnerId, sortierung) }

    override suspend fun ungelesenZaehlen(kontoId: String): Map<String, UInt> = auf { ungelesenZaehlen(kontoId) }

    override suspend fun verbindungPruefen(kontoId: String): Gesundheit = auf { verbindungPruefen(kontoId) }

    override suspend fun vorladen(
        ordnerId: String,
        anzahl: UInt,
    ): UInt = auf { vorladen(ordnerId, anzahl) }

    override suspend fun warteschlangeAbarbeiten(kontoId: String): UInt = auf { warteschlangeAbarbeiten(kontoId) }

    override suspend fun naechsteWeckzeit(kontoId: String): Long? = auf { naechsteWeckzeit(kontoId) }

    override suspend fun schlummerWecken(kontoId: String): UInt = auf { schlummerWecken(kontoId) }

    override suspend fun schlummern(
        ordnerId: String,
        threadIds: List<String>,
        bis: Long,
    ): Verschiebung = auf { schlummern(ordnerId, threadIds, bis) }

    override suspend fun entwurfSenden(entwurfId: String) = auf { entwurfSenden(entwurfId) }

    override suspend fun entwurfVersandKlaeren(
        entwurfId: String,
        gesendet: Boolean,
    ) = auf { entwurfVersandKlaeren(entwurfId, gesendet) }

    override suspend fun gespraecheVerschieben(
        ordnerId: String,
        threadIds: List<String>,
        nachOrdnerId: String,
    ): Verschiebung = auf { gespraecheVerschieben(ordnerId, threadIds, nachOrdnerId) }

    override suspend fun gespraecheWegraeumen(
        ordnerId: String,
        threadIds: List<String>,
        ziel: Ordnerrolle,
    ): Verschiebung = auf { gespraecheWegraeumen(ordnerId, threadIds, ziel) }

    override suspend fun verschiebenRueckgaengig(verschiebung: Verschiebung) =
        auf { verschiebenRueckgaengig(verschiebung) }

    // The assistant. The core's synchronous calls (SQLite, Keystore vault)
    // cannot be moved here without changing their signature: callers run
    // them on the IO dispatcher themselves (AssistantSettingsViewModel).

    override fun assistentEinstellung(): Assistentquelle = kern.assistentEinstellung()

    override fun assistentEinstellen(quelle: Assistentquelle): Assistentquelle = kern.assistentEinstellen(quelle)

    override fun assistentEinschalten(): Assistentquelle = kern.assistentEinschalten()

    override fun assistentOllamaPruefen(adresse: String): Ollamaangabe = kern.assistentOllamaPruefen(adresse)

    override suspend fun assistentOllamaModelle(adresse: String): List<String> = auf { assistentOllamaModelle(adresse) }

    override fun assistentSchluesselSetzen(schluessel: String) = kern.assistentSchluesselSetzen(schluessel)

    override fun assistentSchluesselLoeschen() = kern.assistentSchluesselLoeschen()

    override fun assistentSchluesselVorhanden(): Boolean = kern.assistentSchluesselVorhanden()

    override fun assistentEinwilligung(kontoId: String): Long? = kern.assistentEinwilligung(kontoId)

    override fun assistentEinwilligen(
        kontoId: String,
        ja: Boolean,
    ): Long? = kern.assistentEinwilligen(kontoId, ja)

    override suspend fun assistentZusammenfassen(
        ordnerId: String,
        threadId: String,
    ): String = auf { assistentZusammenfassen(ordnerId, threadId) }

    override suspend fun assistentAntwortVorschlagen(
        ordnerId: String,
        threadId: String,
        hinweis: String?,
    ): String = auf { assistentAntwortVorschlagen(ordnerId, threadId, hinweis) }

    override suspend fun assistentOrdnerVorschlagen(
        ordnerId: String,
        threadId: String,
    ): Ordnervorschlag = auf { assistentOrdnerVorschlagen(ordnerId, threadId) }

    override fun assistentLage(
        ordnerId: String,
        threadId: String,
    ): Assistentlage = kern.assistentLage(ordnerId, threadId)

    override fun assistentLageVergessen(
        ordnerId: String,
        threadId: String,
    ) = kern.assistentLageVergessen(ordnerId, threadId)
}
