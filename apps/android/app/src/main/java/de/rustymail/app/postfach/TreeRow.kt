package de.rustymail.app.postfach

import de.rustymail.core.FolderInfo
import de.rustymail.core.FolderRole

/** One folder in the drawer with its level: 0 on the top level, 1 for a subfolder, and so on. */
data class TreeRow(
    val folder: FolderInfo,
    val level: Int,
)

/**
 * The folders as a tree, as on the desktop (#11775): a subfolder moves directly
 * below its parent, its own subfolders follow it; among siblings the given order
 * stays. The parent comes from the core (`parentId`), nothing is guessed here.
 * A folder whose parent is not in the list stays on level 0 rather than
 * disappear, and so do the folders of a cycle no server should send.
 */
fun folderTree(folders: List<FolderInfo>): List<TreeRow> {
    val position = folders.withIndex().associate { (index, folder) -> folder.id to index }
    val children = List(folders.size) { mutableListOf<Int>() }
    val roots = mutableListOf<Int>()
    folders.forEachIndexed { index, folder ->
        val parent = folder.parentId?.let { position[it] }?.takeIf { it != index }
        if (parent != null) children[parent] += index else roots += index
    }
    val shown = ArrayList<TreeRow>(folders.size)
    val seen = BooleanArray(folders.size)
    val stack = ArrayDeque(roots.reversed().map { it to 0 })
    while (stack.isNotEmpty()) {
        val (index, level) = stack.removeLast()
        if (seen[index]) continue
        seen[index] = true
        shown += TreeRow(folders[index], level)
        children[index].asReversed().forEach { stack.addLast(it to level + 1) }
    }
    folders.forEachIndexed { index, folder -> if (!seen[index]) shown += TreeRow(folder, 0) }
    return shown
}

/** One row of "move to". Not [selectable]: only there to say what the rows below it belong to. */
data class FilingPlace(
    val folder: FolderInfo,
    val level: Int,
    val selectable: Boolean,
)

/**
 * Where mail from the folder [from] can be moved to, as the same tree as the
 * drawer. [from] itself and drafts are no place to move to; they stay as a
 * heading if one lies below them, else "2024" would stand there without "Archiv".
 */
fun filingPlaces(
    folders: List<FolderInfo>,
    from: String?,
): List<FilingPlace> {
    val places =
        folderTree(folders).map { (folder, level) ->
            FilingPlace(folder, level, selectable = folder.id != from && folder.role != FolderRole.DRAFTS)
        }
    return places.filterIndexed { index, place ->
        place.selectable ||
            places.drop(index + 1).takeWhile { it.level > place.level }.any { it.selectable }
    }
}
