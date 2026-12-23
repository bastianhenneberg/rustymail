package de.rustymail.app.postfach

import de.rustymail.kern.OrdnerAnsicht

/** One folder in the drawer with its level: 0 on the top level, 1 for a subfolder, and so on. */
data class TreeRow(
    val folder: OrdnerAnsicht,
    val level: Int,
)

/**
 * The folders as a tree, as on the desktop (#11775): a subfolder moves directly
 * below its parent, its own subfolders follow it; among siblings the given order
 * stays. The parent comes from the core (`parentId`), nothing is guessed here.
 * A folder whose parent is not in the list stays on level 0 rather than
 * disappear, and so do the folders of a cycle no server should send.
 */
fun folderTree(folders: List<OrdnerAnsicht>): List<TreeRow> {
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
