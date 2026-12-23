package de.rustymail.app.einstellungen

/** What the page „Assistent“ can do. */
interface AssistantActions {
    fun back()

    fun choose(choice: SourceChoice)

    fun claudeModel(model: String)

    fun storeKey(key: String)

    fun removeKey()

    fun ollamaAddress(address: String)

    fun fetchModels()

    fun ollamaModel(model: String)

    fun consent(
        kontoId: String,
        on: Boolean,
    )
}
