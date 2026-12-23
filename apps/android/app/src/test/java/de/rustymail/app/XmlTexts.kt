package de.rustymail.app

import de.rustymail.app.ui.Texts
import de.rustymail.core.CoreException
import de.rustymail.core.FolderInfo
import org.w3c.dom.Element
import java.io.File
import java.util.Locale
import javax.xml.parsers.DocumentBuilderFactory

/**
 * [Texts] for unit tests without Android: reads the generated `strings.xml`
 * itself. A view model test thereby sees the very sentence a person reads,
 * German by default, English with `XmlTexts.ENGLISH`. What the core would
 * say (an error, a folder's name) it cannot ask without the native library:
 * the error's class name and the folder's label stand in.
 */
class XmlTexts(
    folder: String,
) : Texts {
    val strings: Map<String, String>
    val plurals: Map<String, Map<String, String>>

    init {
        val document =
            DocumentBuilderFactory
                .newInstance()
                .newDocumentBuilder()
                .parse(File("src/main/res/$folder/strings.xml"))
        strings =
            document
                .getElementsByTagName("string")
                .elements()
                .associate { it.getAttribute("name") to unescape(it.textContent) }
        plurals =
            document
                .getElementsByTagName("plurals")
                .elements()
                .associate { plural ->
                    plural.getAttribute("name") to
                        plural
                            .getElementsByTagName("item")
                            .elements()
                            .associate { it.getAttribute("quantity") to unescape(it.textContent) }
                }
    }

    override fun get(
        id: Int,
        vararg values: Any,
    ): String {
        val text = strings.getValue(name(R.string::class.java, id))
        return if (values.isEmpty()) text else String.format(formatLocale, text, *values)
    }

    override fun plural(
        id: Int,
        count: Int,
        vararg values: Any,
    ): String {
        val forms = plurals.getValue(name(R.plurals::class.java, id))
        val text = forms.getValue(if (count == 1) "one" else "other")
        return String.format(formatLocale, text, *values)
    }

    private val formatLocale: Locale get() = locale

    /**
     * The core's sentence needs its native library. Here, as in the core, a
     * sentence an error carries is passed on (`InvalidInput`); for any other
     * error its name stands in.
     */
    override fun coreError(error: CoreException): String =
        (error as? CoreException.InvalidInput)?.reason ?: error.javaClass.simpleName

    /** The core's name needs its native library; here the label stands in. */
    override fun folderName(folder: FolderInfo): String = folder.label

    companion object {
        val GERMAN by lazy { XmlTexts("values") }
        val ENGLISH by lazy { XmlTexts("values-en") }

        private fun name(
            type: Class<*>,
            id: Int,
        ): String =
            type.fields.firstOrNull { it.getInt(null) == id }?.name
                ?: error("no resource with id $id in ${type.simpleName}")

        private fun org.w3c.dom.NodeList.elements(): List<Element> = (0 until length).map { item(it) as Element }

        /** Android's escapes in a resource: `\'`, `\"`, `\n`, `\\`, `\@`, `\?` and surrounding quotes. */
        fun unescape(raw: String): String {
            val quoted = raw.length >= 2 && raw.startsWith('"') && raw.endsWith('"')
            val text = if (quoted) raw.substring(1, raw.length - 1) else raw
            val out = StringBuilder()
            var i = 0
            while (i < text.length) {
                val c = text[i]
                if (c == '\\' && i + 1 < text.length) {
                    out.append(if (text[i + 1] == 'n') '\n' else text[i + 1])
                    i += 2
                } else {
                    out.append(c)
                    i++
                }
            }
            return out.toString()
        }
    }
}
