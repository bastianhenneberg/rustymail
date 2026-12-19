package de.rustymail.app.aktualisierung

import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.Signature
import java.io.File

/** Was ein APK über sich sagt und womit es unterschrieben ist. */
data class Paket(
    val name: String,
    val code: Long,
    val zertifikate: Set<Signature>,
)

/**
 * Warum [geladen] nicht an Android gehen darf, oder `null`. Android prüft
 * Name und Zertifikat selbst noch einmal; hier geht es um eine Meldung, die
 * jemand versteht, statt eines Installers, der scheitert — oder der unter
 * fremdem Namen eine zweite App anlegt.
 */
fun ablehnung(
    geladen: Paket?,
    installiert: Paket,
): String? =
    when {
        geladen == null -> {
            "Die geladene Datei ist keine lesbare App. Bitte noch einmal versuchen."
        }

        geladen.name != installiert.name -> {
            "Die geladene Datei ist nicht RustyMail und wurde verworfen."
        }

        geladen.zertifikate.isEmpty() || geladen.zertifikate != installiert.zertifikate -> {
            "Die geladene Datei ist anders unterschrieben als diese App und wurde verworfen."
        }

        geladen.code <= installiert.code -> {
            "Die geladene Datei ist nicht neuer als diese App."
        }

        else -> {
            null
        }
    }

/** [ablehnung] für eine Datei, verglichen mit der laufenden App [eigene]. */
fun PackageManager.ablehnung(
    apk: File,
    eigene: String,
): String? =
    ablehnung(
        geladen = getPackageArchiveInfo(apk.path, PackageManager.GET_SIGNING_CERTIFICATES)?.paket(),
        installiert = getPackageInfo(eigene, PackageManager.GET_SIGNING_CERTIFICATES).paket(),
    )

private fun PackageInfo.paket() = Paket(packageName, longVersionCode, signingInfo?.apkContentsSigners.orEmpty().toSet())
