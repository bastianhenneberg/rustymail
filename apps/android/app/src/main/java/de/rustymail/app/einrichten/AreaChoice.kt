package de.rustymail.app.einrichten

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import de.rustymail.app.R
import de.rustymail.core.AccountArea

/**
 * What an account is for: private or business (#12062). The same when setting
 * up an account and in its settings.
 */
@Composable
internal fun AreaChoice(
    area: AccountArea,
    choose: (AccountArea) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.area), style = MaterialTheme.typography.titleMedium)
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
            val areas =
                listOf(
                    AccountArea.PRIVATE to stringResource(R.string.area_private),
                    AccountArea.BUSINESS to stringResource(R.string.area_business),
                )
            areas.forEachIndexed { index, (value, name) ->
                SegmentedButton(
                    selected = area == value,
                    onClick = { choose(value) },
                    shape = SegmentedButtonDefaults.itemShape(index, areas.size),
                ) { Text(name) }
            }
        }
        Text(
            stringResource(R.string.area_explained),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
