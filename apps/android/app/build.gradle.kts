import java.util.Properties

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
    id("org.jlleitschuh.gradle.ktlint")
    id("dev.detekt")
}

kotlin {
    compilerOptions {
        allWarningsAsErrors.set(true)
    }
}

detekt {
    buildUponDefaultConfig = true
    config.setFrom(rootProject.file("config/detekt.yml"))
    // Keine Baseline: Funde werden behoben, nicht verbucht.
}

ktlint {
    version.set("2.0.0") // die Maschine, nicht nur das Plugin
    android.set(true)
}

/**
 * Der Testbau gegen GreenMail (`build.sh --testserver`): Der Kern darin prüft
 * keine Zertifikate. Er bekommt eine eigene App-Kennung und einen eigenen
 * Namen, damit er nie für die echte App gehalten wird, und es gibt ihn nur
 * als Debug-Bau.
 */
val testserver: Boolean = providers.gradleProperty("testserver").orNull == "true"

/**
 * Der Upload-Schlüssel liegt nie im Repo. `signing.properties` (storeFile,
 * storePassword, keyAlias, keyPassword) steht unter
 * ~/.local/share/rustymail-signing/ oder dort, wohin RUSTYMAIL_SIGNING zeigt.
 * Fehlt sie, baut Release wie bisher unsigniert — CI und andere Rechner
 * brechen nicht.
 */
val signierung: Properties? =
    File(
        providers.environmentVariable("RUSTYMAIL_SIGNING").orNull
            ?: "${System.getProperty("user.home")}/.local/share/rustymail-signing/signing.properties",
    ).takeIf { it.isFile }
        ?.let { datei ->
            val werte = Properties()
            datei.inputStream().use { werte.load(it) }
            // Relativ heisst: neben der Datei, nicht im Projekt.
            val schluessel = File(werte.getProperty("storeFile"))
            if (!schluessel.isAbsolute) werte.setProperty("storeFile", File(datei.parentFile, schluessel.path).path)
            werte
        }

/**
 * Die Nummer eines Releases, MAJOR.MINOR.PATCH; release.sh gibt sie mit. Die App
 * vergleicht sie mit den Releases bei GitHub (Fassung.kt). Ohne sie heisst der
 * Bau nach seinem kurzen Commit und sucht nie nach einer neueren Fassung.
 */
val releaseNummer: String? =
    providers.gradleProperty("rustymailVersion").orNull?.also {
        require(Regex("""(0|[1-9]\d{0,8})(\.(0|[1-9]\d{0,8})){2}""").matches(it)) {
            "rustymailVersion „$it“ ist nicht MAJOR.MINOR.PATCH"
        }
    }

/**
 * versionCode aus git: die Zahl der Commits bis HEAD. So steigt der Code mit
 * jedem Stand, und jedes spätere APK lässt sich über das installierte spielen.
 * Ohne git (etwa ein entpacktes Archiv) bleibt es bei 1.
 */
fun git(vararg argumente: String): String? =
    runCatching {
        providers
            .exec {
                commandLine("git", *argumente)
                isIgnoreExitValue = true
            }.standardOutput.asText
            .get()
            .trim()
            .takeIf { it.isNotEmpty() }
    }.getOrNull()

android {
    namespace = "de.rustymail.app"
    compileSdk = 37

    defaultConfig {
        applicationId = "de.rustymail.app"
        minSdk = 29
        targetSdk = 37
        versionCode = git("rev-list", "--count", "HEAD")?.toIntOrNull() ?: 1
        versionName = releaseNummer ?: git("rev-parse", "--short", "HEAD") ?: "0.1.0"
        resValue("string", "app_name", if (testserver) "RustyMail (Testserver)" else "RustyMail")

        // Nur die Architekturen, für die build.sh den Kern baut: Anderswo
        // liesse sich die App installieren und stürzte beim ersten Aufruf ab.
        ndk {
            abiFilters += listOf("arm64-v8a", "x86_64")
        }
    }

    buildFeatures {
        compose = true
        resValues = true
    }

    androidResources {
        // values = German (resources.properties), values-en = English; from
        // these Android 13+ offers the app's own language in its settings.
        generateLocaleConfig = true
    }

    testOptions {
        // Robolectric zeichnet die Compose-Tests auf der JVM mit den Ressourcen der App.
        unitTests.isIncludeAndroidResources = true
    }

    signingConfigs {
        if (signierung != null) {
            create("upload") {
                storeFile = File(signierung.getProperty("storeFile"))
                storePassword = signierung.getProperty("storePassword")
                keyAlias = signierung.getProperty("keyAlias")
                keyPassword = signierung.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        debug {
            if (testserver) applicationIdSuffix = ".testserver"
        }
        release {
            optimization {
                enable = true // R8: Code und Ressourcen schrumpfen
            }
            signingConfigs.findByName("upload")?.let { signingConfig = it }
            // Keine eigenen Regeln: :core bringt die für JNA, die Bindings und
            // den Zertifikatsprüfer mit, jede andere Bibliothek ihre eigenen.
        }
    }

    lint {
        warningsAsErrors = true
        abortOnError = true
        checkReleaseBuilds = true
        error += "UnusedResources"
        // :core samt den erzeugten Bindings: Dort fand Lint schon einmal eine
        // API, die neuer als minSdk ist.
        checkDependencies = true
        // lifecycle-runtime bringt Lint-Prüfungen für eine andere Lint-Fassung
        // mit; Lint überspringt sie mit dieser Warnung, die warningsAsErrors
        // sonst zu einem roten Bau machte.
        disable += "ObsoleteLintCustomCheck"
        // „Es gibt eine neuere Fassung" hängt vom Tag ab, nicht vom Code.
        disable += setOf("AndroidGradlePluginVersion", "GradleDependency", "NewerVersionAvailable")
    }
}

// Den Testbau gibt es nicht als Release: Ein Release ohne Zertifikatsprüfung
// darf nicht einmal versehentlich entstehen.
if (testserver) {
    tasks.matching { it.name.contains("Release") }.configureEach {
        doFirst { error("Testbau (-Ptestserver=true) nur als Debug") }
    }
}

dependencies {
    val bom = platform("androidx.compose:compose-bom:2026.09.00")
    implementation(bom)
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-core")
    implementation("androidx.compose.ui:ui")
    implementation("androidx.lifecycle:lifecycle-process:2.11.1")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-compose:2.11.1")
    implementation("androidx.lifecycle:lifecycle-viewmodel-navigation3:2.11.1")
    implementation("androidx.navigation3:navigation3-runtime:1.2.2")
    implementation("androidx.navigation3:navigation3-ui:1.2.2")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.11.0")
    // UnifiedPush (Apache-2.0): wakes the app through a distributor such as ntfy,
    // without Google Play services. Brings Tink (Apache-2.0) for Web Push.
    implementation("org.unifiedpush.android:connector:3.3.6")
    implementation(project(":core"))

    testImplementation(bom)
    testImplementation("junit:junit:4.13.2")
    testImplementation("org.jetbrains.kotlinx:kotlinx-coroutines-test:1.11.0")
    testImplementation("org.robolectric:robolectric:4.18.1")
    testImplementation("androidx.compose.ui:ui-test-junit4")
    // ui-test bringt Espresso 3.5, das InputManager.getInstance() ruft — in den
    // Android-Fassungen, die Robolectric fährt, gibt es das nicht mehr.
    testImplementation("androidx.test.espresso:espresso-core:3.7.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest")
}
