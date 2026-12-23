package de.rustymail.app

import org.robolectric.RuntimeEnvironment

/**
 * Material's own label on a snackbar's ✕, in the language the test runs in
 * (German by default, see `robolectric.properties`): Material translates it
 * itself, so a test asks Material instead of writing "Dismiss" or „Schließen“.
 */
fun materialDismiss(): String =
    RuntimeEnvironment.getApplication().getString(androidx.compose.material3.R.string.m3c_snackbar_dismiss)
