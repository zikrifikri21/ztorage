package app.ztorage.mobile.ui.screens

import android.content.Intent
import android.net.Uri
import android.provider.Settings
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.ztorage.mobile.data.Prefs
import app.ztorage.mobile.data.ThemeMode
import app.ztorage.mobile.ui.components.Segmented
import app.ztorage.mobile.ui.components.liquid.LiquidToggle
import app.ztorage.mobile.ui.components.springClick
import app.ztorage.mobile.ui.hasStorageAccess
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop

private const val REPO = "https://github.com/zikrifikri21/ztorage"

@Composable
fun SettingsScreen(contentPadding: PaddingValues, onOpenLink: () -> Unit = {}) {
    val ctx = LocalContext.current
    val theme by Prefs.theme.collectAsState()
    val hidden by Prefs.showHidden.collectAsState()
    val grid by Prefs.gridView.collectAsState()
    val version = remember { runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName }.getOrNull() ?: "?" }
    val open = { uri: Uri -> runCatching { ctx.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } }

    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(contentPadding).padding(horizontal = 20.dp), verticalArrangement = androidx.compose.foundation.layout.Arrangement.spacedBy(14.dp)) {
        Text("Settings", style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(bottom = 4.dp))
        Card {
            Label("Theme")
            Segmented(listOf(ThemeMode.System to "System", ThemeMode.Light to "Light", ThemeMode.Dark to "Dark"), theme, Prefs::setTheme, Modifier.padding(top = 10.dp))
            Label("Default view", Modifier.padding(top = 18.dp))
            Segmented(listOf(true to "Grid", false to "List"), grid, Prefs::setGridView, Modifier.padding(top = 10.dp))
        }
        Card {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Label("Show hidden files")
                    Sub("Files and folders starting with a dot")
                }
                Toggle(hidden, Prefs::setShowHidden)
            }
        }
        Card(Modifier.springClick(onOpenLink, pressedScale = 0.98f)) {
            Label("Send to device")
            Sub("Transfer files to your other phones and computers over Wi-Fi. Local only.")
        }
        Card(Modifier.springClick({ runCatching { ctx.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${ctx.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) } }, pressedScale = 0.98f)) {
            Label("Storage access")
            Sub(if (hasStorageAccess(ctx)) "All files access granted. Tap to review in system settings." else "Not granted. Tap to open system settings.")
        }
        Card {
            Label("About")
            Sub("Ztorage $version", Modifier.padding(top = 6.dp))
            Text(
                REPO.removePrefix("https://"), color = MaterialTheme.colorScheme.primary, style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.padding(top = 6.dp).springClick({ open(Uri.parse(REPO)) }),
            )
            Sub("Open source. Liquid glass by Kyant0/AndroidLiquidGlass (Apache 2.0), icons by Hugeicons, Plus Jakarta Sans (OFL).", Modifier.padding(top = 10.dp))
        }
    }
}

@Composable
private fun Card(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) =
    Column(
        modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.06f)).padding(18.dp),
        content = content,
    )

@Composable
private fun Label(text: String, modifier: Modifier = Modifier) = Text(text, style = MaterialTheme.typography.titleMedium, modifier = modifier)

@Composable
private fun Sub(text: String, modifier: Modifier = Modifier) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = modifier)

/** LiquidToggle needs a backdrop that is a SIBLING below it (the screen itself lives inside the shell's backdrop layer), so it gets its own. */
@Composable
private fun Toggle(checked: Boolean, onChange: (Boolean) -> Unit) {
    val bd = rememberLayerBackdrop()
    Box {
        Box(Modifier.matchParentSize().layerBackdrop(bd).background(MaterialTheme.colorScheme.background).background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.06f)))
        LiquidToggle(checked, onChange, bd)
    }
}
