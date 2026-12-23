package de.rustymail.app.lesen

import de.rustymail.app.Hauptthread
import de.rustymail.app.quelle
import de.rustymail.app.unbenutzterKern
import de.rustymail.kern.AnhangAnsicht
import de.rustymail.kern.Anhanginhalt
import de.rustymail.kern.Fehler
import de.rustymail.kern.KernInterface
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AttachmentViewModelTest {
    @get:Rule val haupt = Hauptthread()

    @get:Rule val temp = TemporaryFolder()

    private var name = "Rechnung Dezember.pdf"
    private var missing = false

    private val kern =
        object : KernInterface by unbenutzterKern() {
            override suspend fun anhang(anhangId: String): Anhanginhalt {
                if (missing) throw Fehler.NichtGefunden("n1/anhang/0")
                return Anhanginhalt(name, "application/PDF; name=x", "%PDF-1.4".toByteArray())
            }
        }

    private fun anhang(id: String = "n1/anhang/0") =
        AnhangAnsicht(id, name, "application/pdf", 8u, inline = false, contentId = null)

    @Test
    fun an_attachment_is_handed_over_as_a_file_of_its_own() =
        runTest(haupt.dispatcher) {
            val folder = temp.newFolder("attachments")
            val attachments = AttachmentViewModel(quelle(kern), folder, haupt.dispatcher)
            attachments.open(anhang())
            val handover = attachments.handover.first()
            assertEquals("Rechnung Dezember.pdf", handover.file.name)
            assertEquals("application/pdf", handover.mediaType)
            assertFalse(handover.share)
            assertEquals("%PDF-1.4", handover.file.readText())
            assertTrue(handover.file.canonicalPath.startsWith(folder.canonicalPath))
            assertNull(attachments.busy.value)

            // Only the last one stays.
            attachments.share(anhang("n1/anhang/1"))
            val second = attachments.handover.first()
            assertTrue(second.share)
            assertFalse(handover.file.exists())
            assertTrue(second.file.exists())
        }

    /** The sender chooses the name: it never leaves the folder. */
    @Test
    fun a_name_with_a_path_stays_in_the_folder() =
        runTest(haupt.dispatcher) {
            name = "../../shared_prefs/einstellungen.xml"
            val folder = temp.newFolder("attachments")
            val attachments = AttachmentViewModel(quelle(kern), folder, haupt.dispatcher)
            attachments.open(anhang())
            val handover = attachments.handover.first()
            assertEquals("einstellungen.xml", handover.file.name)
            assertEquals(
                folder.canonicalPath,
                handover.file.parentFile!!
                    .parentFile!!
                    .canonicalPath,
            )
        }

    @Test
    fun a_missing_attachment_is_a_sentence() =
        runTest(haupt.dispatcher) {
            missing = true
            val attachments = AttachmentViewModel(quelle(kern), temp.newFolder("attachments"), haupt.dispatcher)
            attachments.open(anhang())
            testScheduler.advanceUntilIdle()
            assertEquals("Nicht gefunden: n1/anhang/0", attachments.message.value)
            assertNull(attachments.busy.value)
        }

    @Test
    fun names_and_types_are_made_safe() {
        assertEquals("Anhang", safeName("../.."))
        assertEquals("bericht.pdf", safeName("""C:\Users\x\bericht.pdf"""))
        assertEquals("profile", safeName(".profile"))
        assertEquals("ab.txt", safeName("a\u0000b.txt"))
        assertEquals("text/plain", mediaType("Text/Plain; charset=utf-8"))
        assertEquals("application/octet-stream", mediaType(""))
    }
}
