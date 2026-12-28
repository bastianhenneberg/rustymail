package de.rustymail.app.postfach

import java.lang.reflect.Proxy

/**
 * Writes down what the list asks for: the function and what it was given. Not "mehr", the
 * list reaching its end.
 */
internal fun recordedActions(done: MutableList<String>): PostfachAktionen =
    Proxy.newProxyInstance(
        PostfachAktionen::class.java.classLoader,
        arrayOf(PostfachAktionen::class.java),
    ) { proxy, method, given ->
        when (method.name) {
            // Compose compares what it remembers.
            "equals" -> {
                proxy === given[0]
            }

            "hashCode" -> {
                System.identityHashCode(proxy)
            }

            "mehr" -> {
                null
            }

            else -> {
                done += (listOf(method.name) + given.orEmpty()).joinToString(" ")
                null
            }
        }
    } as PostfachAktionen
