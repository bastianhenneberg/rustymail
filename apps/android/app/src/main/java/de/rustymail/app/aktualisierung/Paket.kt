package de.rustymail.app.aktualisierung

import android.annotation.SuppressLint
import android.content.pm.PackageInfo
import android.content.pm.PackageManager
import android.content.pm.Signature
import android.os.Build
import de.rustymail.app.R
import de.rustymail.app.ui.Texts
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
    texts: Texts,
    geladen: Paket?,
    installiert: Paket,
): String? =
    when {
        geladen == null -> {
            texts.get(R.string.update_file_not_an_app)
        }

        geladen.name != installiert.name -> {
            texts.get(R.string.update_file_not_rustymail)
        }

        geladen.zertifikate.isEmpty() || geladen.zertifikate != installiert.zertifikate -> {
            texts.get(R.string.update_file_signed_differently)
        }

        geladen.code <= installiert.code -> {
            texts.get(R.string.update_file_not_newer)
        }

        else -> {
            null
        }
    }

/** [ablehnung] für eine Datei, verglichen mit der laufenden App [eigene]. */
fun PackageManager.ablehnung(
    texts: Texts,
    apk: File,
    eigene: String,
): String? =
    ablehnung(
        texts,
        geladen = getPackageArchiveInfo(apk.path, zertifikateEinerDatei())?.paket(),
        installiert = getPackageInfo(eigene, PackageManager.GET_SIGNING_CERTIFICATES).paket(),
    )

/**
 * Android 10 liest die Zertifikate einer Datei nur mit dem alten Merkmal
 * (gemessen: sonst ist `signingInfo` leer). Verglichen wird auch dort
 * `signingInfo`, nie das alte Feld, um das es der Warnung von Lint geht.
 */
@SuppressLint("PackageManagerGetSignatures")
@Suppress("DEPRECATION")
private fun zertifikateEinerDatei(): Int =
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
        PackageManager.GET_SIGNING_CERTIFICATES
    } else {
        PackageManager.GET_SIGNING_CERTIFICATES or PackageManager.GET_SIGNATURES
    }

private fun PackageInfo.paket() = Paket(packageName, longVersionCode, signingInfo?.apkContentsSigners.orEmpty().toSet())
