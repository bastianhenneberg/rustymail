package de.rustymail.app.aktualisierung

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** Eine veröffentlichte Fassung: MAJOR.MINOR.PATCH, wie `versionName` und das Tag sie nennen. */
data class Fassung(
    val major: Int,
    val minor: Int,
    val patch: Int,
) : Comparable<Fassung> {
    override fun compareTo(other: Fassung): Int = FOLGE.compare(this, other)

    override fun toString(): String = "$major.$minor.$patch"

    /** Das APK dieser Fassung am GitHub-Release. Selbst gebaut, nicht aus der Antwort übernommen. */
    val apk: String get() = "$RELEASES/download/$TAG$this/$APK"

    companion object {
        private val FOLGE = compareBy(Fassung::major, Fassung::minor, Fassung::patch)

        private val FORM = Regex("""(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})""")

        /**
         * `null` für alles andere: ein Suffix, ein „v“, ein fehlender Teil, eine
         * zu lange Zahl — und für den kurzen Commit, den ein Bau ohne Release trägt.
         */
        fun lesen(text: String): Fassung? =
            FORM.matchEntire(text)?.destructured?.let { (major, minor, patch) ->
                Fassung(major.toInt(), minor.toInt(), patch.toInt())
            }
    }
}

private const val RELEASES = "https://github.com/bastianhenneberg/rustymail/releases"

// Beides legt apps/android/release.sh so an.
private const val TAG = "android-v"
private const val APK = "rustymail-android.apk"

/**
 * Die neueste Fassung aus der Release-Liste von GitHub. Nicht `releases/latest`:
 * Das ist das neueste des ganzen Repos, und ein Release nur für den Desktop
 * verdeckte dort das der App. `null`, wenn keines ein fertiges APK trägt.
 */
fun neuesteFassung(antwort: String): Fassung? =
    try {
        JSONArray(antwort).objekte().mapNotNull(::fassung).maxOrNull()
    } catch (_: JSONException) {
        null
    }

private fun fassung(release: JSONObject): Fassung? {
    val tag = release.getString("tag_name")
    val apkDa =
        release.getJSONArray("assets").objekte().any {
            it.getString("name") == APK && it.getString("state") == "uploaded"
        }
    val fertig = !release.getBoolean("draft") && !release.getBoolean("prerelease")
    return if (apkDa && fertig && tag.startsWith(TAG)) Fassung.lesen(tag.removePrefix(TAG)) else null
}

private fun JSONArray.objekte(): List<JSONObject> = (0 until length()).map(::getJSONObject)
