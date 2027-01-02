package de.rustymail.app.postfach

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import de.rustymail.app.R
import de.rustymail.app.kern.AreaFilter
import de.rustymail.core.AccountInfo
import de.rustymail.core.ListFilter
import de.rustymail.core.SortOrder
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update

private val PostfachZustand.accountsInArea: List<AccountInfo> get() = konten.filter(area::shows)

/**
 * What the drawer lists: the accounts of the chosen area, and the open one.
 * A notification may have opened an account of the other area; it is listed
 * until one chooses something else, or its folders would seem to belong to
 * the accounts above them.
 */
internal val PostfachZustand.shownAccounts: List<AccountInfo>
    get() = konten.filter { area.shows(it) || it.id == kontoId }

/** There are accounts, but none in the chosen area. */
internal val PostfachZustand.noAccountInArea: Boolean
    get() = kontoId == null && konten.isNotEmpty() && accountsInArea.isEmpty()

/** "Alle · Privat · Geschäftlich": which accounts the mailbox shows (#12120). */
class AreaSelection(
    private val state: MutableStateFlow<PostfachZustand>,
    private val remember: (AreaFilter) -> Unit,
    private val openAccount: (String) -> Unit,
) {
    fun choose(filter: AreaFilter) {
        if (state.value.area == filter) return
        remember(filter)
        state.update { it.copy(area = filter) }
        settle()
    }

    /**
     * Mail of a hidden account does not stay on the screen: the first account
     * that is shown takes its place, or an empty list.
     */
    fun settle() {
        val now = state.value
        val shown = now.accountsInArea
        when {
            shown.any { it.id == now.kontoId } -> Unit
            shown.isNotEmpty() -> openAccount(shown.first().id)
            now.konten.isNotEmpty() -> state.update { it.withoutAccount() }
        }
    }

    /**
     * After the accounts were read again. One that was on the screen without
     * being in the area stays: a notification opened it, and its mail is what
     * one wants to see.
     */
    fun reread(accounts: List<AccountInfo>) {
        val before = state.value
        state.update { it.copy(konten = accounts) }
        val wasInArea = before.accountsInArea.any { it.id == before.kontoId }
        val gone = accounts.none { it.id == before.kontoId }
        if (gone || wasInArea) settle()
    }
}

private fun PostfachZustand.withoutAccount() =
    copy(
        kontoId = null,
        ordner = emptyList(),
        ordnerId = null,
        spamFolder = null,
        trashFolder = null,
        zeilen = emptyList(),
        weitereMarke = null,
        laedt = false,
        auswahl = emptySet(),
        trashStep = trashStep.folderLeft(),
        filter = ListFilter.ALL,
        sortierung = SortOrder.NEWEST_FIRST,
        aeltereBeimServer = false,
        nachschub = Nachschub.Wartet,
        geblaettert = false,
        // An answer still on its way belongs to the account that is gone.
        listenstand = listenstand + 1,
    )

@Composable
internal fun AreaSwitch(
    filter: AreaFilter,
    choose: (AreaFilter) -> Unit,
    modifier: Modifier = Modifier,
) {
    SingleChoiceSegmentedButtonRow(modifier.fillMaxWidth()) {
        AreaFilter.entries.forEachIndexed { index, choice ->
            SegmentedButton(
                selected = choice == filter,
                onClick = { choose(choice) },
                shape = SegmentedButtonDefaults.itemShape(index, AreaFilter.entries.size),
                // The longest word gets the most room, and no tick takes any of it.
                modifier = Modifier.weight(if (choice == AreaFilter.BUSINESS) LONGEST else 1f),
                icon = {},
            ) { Text(areaName(choice), maxLines = 1, overflow = TextOverflow.Ellipsis) }
        }
    }
}

@Composable
private fun areaName(filter: AreaFilter) =
    stringResource(
        when (filter) {
            AreaFilter.ALL -> R.string.area_all
            AreaFilter.PRIVATE -> R.string.area_private
            AreaFilter.BUSINESS -> R.string.area_business
        },
    )

private const val LONGEST = 1.4f
