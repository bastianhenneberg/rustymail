package de.rustymail.app.postfach

import de.rustymail.app.ordner
import de.rustymail.core.FolderRole
import org.junit.Assert.assertEquals
import org.junit.Test

class FolderTreeTest {
    private fun unter(
        pfad: String,
        eltern: String?,
    ) = ordner(pfad, FolderRole.OTHER).copy(parentId = eltern?.let { "k1/$it" })

    /** A subfolder moves directly below its parent; siblings keep their order. */
    @Test
    fun subfolders_follow_their_parent_one_level_further_in() {
        val tree =
            folderTree(
                listOf(
                    ordner("INBOX", FolderRole.INBOX),
                    unter("Projekte", null),
                    unter("Rechnungen", "INBOX"),
                    unter("Garten", "Projekte"),
                    unter("Beete", "Garten"),
                ),
            )
        assertEquals(
            listOf("INBOX" to 0, "Rechnungen" to 1, "Projekte" to 0, "Garten" to 1, "Beete" to 2),
            tree.map { it.folder.path to it.level },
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
        assertEquals(listOf("Waise" to 0, "A" to 0, "B" to 0), tree.map { it.folder.path to it.level })
    }

    private val archive =
        listOf(
            ordner("2024", FolderRole.OTHER).copy(parentId = "k1/Archiv"),
            ordner("Kunden", FolderRole.OTHER),
            ordner("Entwürfe", FolderRole.DRAFTS),
            ordner("Archiv", FolderRole.ARCHIVE),
            ordner("2023", FolderRole.OTHER).copy(parentId = "k1/Archiv"),
            ordner("INBOX", FolderRole.INBOX),
        )

    private fun shown(from: String?) =
        filingPlaces(sortiert(archive), from).map { Triple(it.folder.path, it.level, it.selectable) }

    /** From the list as the server sends it: system folders on top, the years below the archive. */
    @Test
    fun the_years_stand_below_the_archive_when_moving() {
        assertEquals(
            listOf(
                Triple("Archiv", 0, true),
                Triple("2023", 1, true),
                Triple("2024", 1, true),
                Triple("Kunden", 0, true),
            ),
            shown(from = "k1/INBOX"),
        )
    }

    /** Moving out of the archive: it is no target, but still says what the years belong to. */
    @Test
    fun the_folder_moved_from_stays_as_heading_of_its_subfolders() {
        assertEquals(
            listOf(
                Triple("INBOX", 0, true),
                Triple("Archiv", 0, false),
                Triple("2023", 1, true),
                Triple("2024", 1, true),
                Triple("Kunden", 0, true),
            ),
            shown(from = "k1/Archiv"),
        )
        assertEquals(listOf("INBOX", "Archiv", "2024", "Kunden"), shown(from = "k1/2023").map { it.first })
    }
}
