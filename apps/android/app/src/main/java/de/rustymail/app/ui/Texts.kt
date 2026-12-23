package de.rustymail.app.ui

import android.content.Context
import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import de.rustymail.app.R
import de.rustymail.core.CoreException
import de.rustymail.core.FolderInfo
import de.rustymail.core.coreErrorText
import de.rustymail.core.folderDisplayName
import java.util.Locale

/**
 * The app's texts where no composable asks for them: in view models, in
 * notifications, in the update. They come from `strings.xml`, which
 * `crates/mail-texts` generates; German in `values`, English in `values-en`.
 *
 * In unit tests without Android a reader of the generated files stands in
 * (`XmlTexts`), so a test still sees the sentence a person reads. The
 * texts that come from the core ([coreError], [folderName]) need the native
 * library; there it stands in for them too.
 */
interface Texts {
    fun get(
        @StringRes id: Int,
        vararg values: Any,
    ): String

    fun plural(
        @PluralsRes id: Int,
        count: Int,
        vararg values: Any,
    ): String

    /**
     * The language the resources chose, for dates and numbers. Not the
     * system's: on a phone set to French, then English, the app speaks English
     * and must not write „lundi“ beside English buttons.
     */
    val locale: Locale get() = Locale.forLanguageTag(get(R.string.language_code))

    /**
     * The core's sentence for one of its errors, in the language the app
     * passed to it (`setLanguage`). The app keeps no sentences of its own
     * for the core's errors.
     */
    fun coreError(error: CoreException): String = coreErrorText(error)

    /** A folder's name as the core calls it: system folders alike in every account and language. */
    fun folderName(folder: FolderInfo): String = folderDisplayName(folder.role, folder.label)
}

/**
 * The texts from the app's resources, in the language Android chose for them.
 * Asks [context] each time: after a change of language it hands out new
 * resources.
 */
class ResourceTexts(
    private val context: Context,
) : Texts {
    private val resources get() = context.resources

    override fun get(
        @StringRes id: Int,
        vararg values: Any,
    ): String = if (values.isEmpty()) resources.getString(id) else resources.getString(id, *values)

    override fun plural(
        @PluralsRes id: Int,
        count: Int,
        vararg values: Any,
    ): String = resources.getQuantityString(id, count, *values)
}

/** The texts for a composable; new when the configuration (the language) changes. */
@Composable
fun texts(): Texts {
    val configuration = LocalConfiguration.current
    val context = LocalContext.current
    return remember(configuration, context) { ResourceTexts(context) }
}
