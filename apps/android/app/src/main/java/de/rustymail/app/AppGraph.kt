package de.rustymail.app

import android.content.Context
import android.net.ConnectivityManager
import android.os.SystemClock
import android.os.storage.StorageManager
import android.util.Log
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import de.rustymail.app.aktualisierung.Aktualisierung
import de.rustymail.app.aktualisierung.ApkLaden
import de.rustymail.app.aktualisierung.Installation
import de.rustymail.app.aktualisierung.Uebergabe
import de.rustymail.app.aktualisierung.ablehnung
import de.rustymail.app.aktualisierung.releaseListe
import de.rustymail.app.kern.AnmeldeDienst
import de.rustymail.app.kern.AreaFilterChoice
import de.rustymail.app.kern.AttachmentPlaceChoice
import de.rustymail.app.kern.Benachrichtigungen
import de.rustymail.app.kern.Browserlauf
import de.rustymail.app.kern.Darstellung
import de.rustymail.app.kern.DateiTresor
import de.rustymail.app.kern.Ereignisse
import de.rustymail.app.kern.Farbwahl
import de.rustymail.app.kern.KernQuelle
import de.rustymail.app.kern.KeystoreVersiegler
import de.rustymail.app.kern.MailFontChoice
import de.rustymail.app.kern.NetworkReturn
import de.rustymail.app.kern.Postmelder
import de.rustymail.app.kern.Quittungen
import de.rustymail.app.kern.ReadingOrderChoice
import de.rustymail.app.kern.RustKern
import de.rustymail.app.kern.RustLauscher
import de.rustymail.app.kern.SystemAnzeige
import de.rustymail.app.kern.Wache
import de.rustymail.app.lesen.ReplyHandover
import de.rustymail.app.lesen.Suggestions
import de.rustymail.app.push.PushJobs
import de.rustymail.app.push.PushStore
import de.rustymail.app.push.Pushes
import de.rustymail.app.push.UnifiedPushDistributors
import de.rustymail.app.ui.ResourceTexts
import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Woraus die Bildschirme gebaut werden: der Kern samt Tresor und Ereignissen,
 * die Wache über die Konten und ein Bereich für Arbeit, die einen Bildschirm
 * überlebt (das letzte Speichern eines Entwurfs).
 */
class AppGraph(
    kontext: Context,
    io: CoroutineDispatcher = Dispatchers.IO,
) {
    val ereignisse = Ereignisse()

    /** What view models, notifications and the update say, in the app's language. */
    val texts: Texts = ResourceTexts(kontext)

    /** Mail und Zugangsdaten beide ohne Sicherung: siehe Manifest. */
    val kern: KernQuelle =
        RustKern(
            datenverzeichnis = File(kontext.noBackupFilesDir, "postfach"),
            tresor =
                DateiTresor(
                    File(kontext.noBackupFilesDir, "tresor"),
                    KeystoreVersiegler(),
                    texts,
                    melden = { Log.w("RustyMail", "Keystore-Vorgang gescheitert", it) },
                ),
            hoerer = ereignisse,
            io = io,
        )

    /**
     * Anmeldung bei Google und Microsoft im Browser. Zurück in die App geht
     * es über das Schema der App-Kennung ([RueckkehrActivity]).
     */
    val browserlauf =
        Browserlauf(
            kern,
            lauscher = { RustLauscher.oeffnen("${kontext.packageName}://anmeldung", io) },
            vorn = ::aufVornWarten,
            wachHalten = { AnmeldeDienst.wachHalten(kontext) },
        )

    /** Hell, dunkel, System — wie auf dem Desktop eine eigene Datei. */
    val darstellung = Darstellung(File(kontext.filesDir, "darstellung"))

    /** Standard oder Bienenstock, daneben in einer eigenen Datei. */
    val farbwahl = Farbwahl(File(kontext.filesDir, "farbschema"))

    /** Oldest or newest first in a conversation, for this device. */
    val readingOrder = ReadingOrderChoice(File(kontext.filesDir, "reading_order"))
    val attachmentPlace = AttachmentPlaceChoice(File(kontext.filesDir, "attachment_place"))
    val mailFont = MailFontChoice(File(kontext.filesDir, "mailschrift"))

    /** Whose accounts the mailbox shows; notifications do not ask it. */
    val areaFilter = AreaFilterChoice(File(kontext.filesDir, "area"))

    /** Rückgängig für Bildschirme, die nach dem Umzug zugehen. */
    val quittungen = Quittungen()

    val bereich = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)

    /** Suggested replies and folders; they outlive the conversation's screen. */
    val suggestions = Suggestions(kern, bereich, texts)
    val replyHandover = ReplyHandover()

    /** Die laufende Fassung: die Nummer des Releases, sonst der kurze Commit. */
    val version: String =
        kontext.packageManager
            .getPackageInfo(kontext.packageName, 0)
            .versionName
            .orEmpty()

    /** Ob es bei GitHub eine neuere Fassung der App gibt. */
    val aktualisierung =
        Aktualisierung(
            app = version,
            bereich = bereich,
            uhr = SystemClock::elapsedRealtime,
        ) { releaseListe(io) }

    /** Gibt die neue Fassung an Android und hört dessen Antwort. */
    val uebergabe = Uebergabe(kontext, io, vorn = ::aufVornWarten)

    /** Lädt und installiert die neue Fassung, wenn jemand „Aktualisieren“ antippt. */
    val installation =
        Installation(
            bereich = bereich,
            laden =
                ApkLaden(
                    ordner = File(kontext.cacheDir, "aktualisierung"),
                    io = io,
                    // Räumt dafür, wenn nötig, den Cache anderer Apps.
                    reservieren = kontext.getSystemService(StorageManager::class.java)::allocateBytes,
                    texts = texts,
                )::laden,
            ablehnung = { apk ->
                withContext(io) { kontext.packageManager.ablehnung(texts, apk, kontext.packageName) }
            },
            uebergeben = uebergabe::uebergeben,
        )

    /** Ob neue Post sich meldet — wie die Darstellung eine eigene Datei. */
    val benachrichtigungen = Benachrichtigungen(File(kontext.filesDir, "benachrichtigungen"))

    /** Neue Post als Benachrichtigung, solange die App läuft, aber nicht vorn ist. */
    val postmelder =
        Postmelder(texts, benachrichtigungen, SystemAnzeige(kontext), { vorn }) { kontoId ->
            try {
                val konten = kern.kern().accounts()
                if (konten.size > 1) konten.firstOrNull { it.id == kontoId }?.label else null
            } catch (_: CoreException) {
                null
            }
        }

    /** New mail while the app is closed, for accounts whose server can push. */
    val pushes =
        Pushes(
            kern,
            PushStore(File(kontext.filesDir, "push")),
            UnifiedPushDistributors(kontext),
            texts,
            mayNotify = { postmelder.wach },
            timer = PushJobs.timer(kontext),
        )

    /** Something push depends on has changed, or the app is in front: see [Pushes.refresh]. */
    fun refreshPushes() {
        bereich.launch { pushes.refresh() }
    }

    /** Vorn oder nicht, nach dem Prozess (`RustyMailApplication`). */
    var vorn = false

    val wache = Wache(kern, bereich) { postmelder.wach }

    val networkReturn = NetworkReturn(kontext.getSystemService(ConnectivityManager::class.java), wache::networkBack)

    /**
     * Trägt Bestand von vor dem Suchindex nach, stapelweise bis nichts mehr
     * fehlt. Jeder Stapel ist für sich gesichert; ein Abbruch kostet nichts.
     */
    fun sucheNachtragen() {
        bereich.launch {
            try {
                val kern = kern.kern()
                do {
                    val nachgetragen = kern.fillInSearch(STAPEL)
                } while (nachgetragen > 0u)
            } catch (_: CoreException) {
                // Beim nächsten Start weiter.
            }
        }
    }

    private suspend fun aufVornWarten() {
        ProcessLifecycleOwner
            .get()
            .lifecycle.currentStateFlow
            .first { it.isAtLeast(Lifecycle.State.STARTED) }
    }

    private companion object {
        const val STAPEL = 200u
    }
}
