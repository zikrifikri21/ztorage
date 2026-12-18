package app.ztorage.mobile.ui.components.liquid

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import app.ztorage.mobile.R
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop

/** Test page (not wired anywhere): all four controls over a colourful gradient layerBackdrop. */
@Composable
fun LiquidShowcase() {
    val backdrop = rememberLayerBackdrop()
    var checked by remember { mutableStateOf(true) }
    var slider by remember { mutableFloatStateOf(0.4f) }
    var tab by remember { mutableIntStateOf(0) }
    val tabs = remember {
        listOf(LiquidTab(R.drawable.ic_home, "Home"), LiquidTab(R.drawable.ic_folder, "Folders"), LiquidTab(R.drawable.ic_settings, "Settings"))
    }
    Box(Modifier.fillMaxSize()) {
        // the layer being sampled; glass must NOT be inside it
        Box(
            Modifier.fillMaxSize().layerBackdrop(backdrop)
                .background(Brush.linearGradient(listOf(Color(0xFFFF6A88), Color(0xFFFFB347), Color(0xFF4FACFE), Color(0xFF7B2FF7))))
        )
        Column(
            Modifier.fillMaxSize().padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(28.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text("Liquid glass", color = MaterialTheme.colorScheme.onSurface)
            LiquidToggle(checked, { checked = it }, backdrop)
            LiquidSlider(slider, { slider = it }, 0f..1f, backdrop, Modifier.padding(horizontal = 16.dp))
            LiquidSlider(slider, { slider = it }, 0f..1f, backdrop, Modifier.padding(horizontal = 16.dp), steps = 4)
            LiquidButton({ checked = !checked }, backdrop) { Text("+", color = MaterialTheme.colorScheme.onSurface) }
            LiquidBottomTabs(tab, { tab = it }, backdrop, tabs, Modifier.fillMaxWidth())
        }
    }
}
