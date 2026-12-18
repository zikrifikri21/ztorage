package app.ztorage.mobile.ui.components

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.material3.MaterialTheme
import com.kyant.backdrop.Backdrop
import com.kyant.backdrop.drawBackdrop
import com.kyant.backdrop.effects.blur
import com.kyant.backdrop.effects.lens
import com.kyant.backdrop.effects.vibrancy
import com.kyant.backdrop.isRenderEffectSupported
import com.kyant.backdrop.isRuntimeShaderSupported

/**
 * Liquid-glass surface from Kyant0/AndroidLiquidGlass. Blur needs Android 12 (API 31) and the lens refraction shader
 * Android 13 (API 33); below that the library skips the effects, so we draw a denser plain translucent fill instead.
 */
@Composable
fun Modifier.glass(
    backdrop: Backdrop,
    shape: Shape,
    tint: Color = MaterialTheme.colorScheme.surface,
    alpha: Float = 0.55f,
    blur: Dp = 6.dp,
    lens: Boolean = true,
): Modifier {
    val fill = tint.copy(alpha = if (isRenderEffectSupported()) alpha else maxOf(alpha, 0.92f))
    return drawBackdrop(
        backdrop = backdrop,
        shape = { shape },
        effects = {
            vibrancy()
            blur(blur.toPx())
            if (lens && isRuntimeShaderSupported()) lens(12.dp.toPx(), 24.dp.toPx())
        },
        onDrawSurface = { drawRect(fill) },
    )
}

@Composable
fun GlassButton(
    backdrop: Backdrop,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 44.dp,
    tint: Color = MaterialTheme.colorScheme.surface,
    alpha: Float = 0.55f,
    content: @Composable () -> Unit,
) {
    Box(
        modifier
            .size(size)
            .glass(backdrop, CircleShape, tint, alpha)
            .clip(CircleShape)
            .clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { content() }
}
