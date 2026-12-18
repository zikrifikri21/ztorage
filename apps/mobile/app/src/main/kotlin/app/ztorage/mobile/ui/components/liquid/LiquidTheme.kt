// Ported from Kyant0/AndroidLiquidGlass (catalog sample, tag 2.0.2), Apache License 2.0, Copyright Kyant.
// https://github.com/Kyant0/AndroidLiquidGlass - see THIRD_PARTY_NOTICES.md. Adapted for Ztorage.
package app.ztorage.mobile.ui.components.liquid

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance

/** Upstream uses isSystemInDarkTheme() and hard-coded iOS colours; we follow the app's own scheme instead. */
@Composable
internal fun isLightScheme(): Boolean = MaterialTheme.colorScheme.background.luminance() > 0.5f

/** Unchecked track / slider rail colour. */
@Composable
internal fun liquidTrackColor(): Color =
    MaterialTheme.colorScheme.onSurface.copy(alpha = if (isLightScheme()) 0.2f else 0.36f)
