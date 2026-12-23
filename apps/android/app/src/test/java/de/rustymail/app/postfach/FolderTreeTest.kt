package de.rustymail.app.postfach

import de.rustymail.app.ordner
import de.rustymail.kern.Ordnerrolle
import org.junit.Assert.assertEquals
import org.junit.Test

class FolderTreeTest {
    private fun unter(
        pfad: String,
        eltern: String?,
    ) = ordner(pfad, Ordnerrolle.SONSTIGER).copy(parentId = eltern?.let { "k1/$it" })

    /** A subfolder moves directly below its parent; siblings keep their order. */
    @Test
    fun subfolders_follow_their_parent_one_level_further_in() {
        val tree =
            folderTree(
                listOf(
                    ordner("INBOX", Ordnerrolle.EINGANG),
                    unter("Projekte", null),
                    unter("Rechnungen", "INBOX"),
                    unter("Garten", "Projekte"),
                    unter("Beete", "Garten"),
                ),
            )
        assertEquals(
            listOf("INBOX" to 0, "Rechnungen" to 1, "Projekte" to 0, "Garten" to 1, "Beete" to 2),
            tree.map { it.folder.pfad to it.level },
        )
    }

    /** A parent missing from the list, or a cycle, never loses a folder. */
    @Test
    fun an_unknown_parent_or_a_cycle_keeps_every_folder_on_level_zero() {
        val tree =
            folderTree(
                listOf(
                    unter("Waise", "Gibtsnicht"),
                    unter("A", "B"),
                    unter("B", "A"),
                ),
            )
        assertEquals(listOf("Waise" to 0, "A" to 0, "B" to 0), tree.map { it.folder.pfad to it.level })
    }
}
