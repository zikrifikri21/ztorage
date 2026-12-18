package app.ztorage.mobile.ui.components

import androidx.compose.foundation.combinedClickable
import androidx.compose.ui.composed
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.graphicsLayer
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
    val press = remember { MutableInteractionSource() }
    val pressed by press.collectIsPressedAsState()
    val scale by animateFloatAsState(if (pressed) 0.86f else 1f, Motion.press, label = "press")
    Box(
        modifier
            .graphicsLayer { scaleX = scale; scaleY = scale }
            .size(size)
            .glass(backdrop, CircleShape, tint, alpha)
            .clip(CircleShape)
            .clickable(press, null, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { content() }
}

/**
 * Tap target with spring feedback: the element squeezes under the finger and rebounds with a small overshoot, instead of a flat
 * ripple. Put it FIRST in the modifier chain so the background and clip that follow scale with it.
 */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
fun Modifier.springClick(onClick: () -> Unit, onLongClick: (() -> Unit)? = null, enabled: Boolean = true, pressedScale: Float = 0.94f): Modifier =
    composed {
        val src = remember { MutableInteractionSource() }
        val pressed by src.collectIsPressedAsState()
        val s by animateFloatAsState(if (pressed) pressedScale else 1f, Motion.press, label = "press")
        graphicsLayer { scaleX = s; scaleY = s }
            .combinedClickable(interactionSource = src, indication = null, enabled = enabled, onLongClick = onLongClick, onClick = onClick)
    }

/** One set of springs for the whole app, so every open/close feels like the same material. */
object Motion {
    val press = spring<Float>(dampingRatio = Spring.DampingRatioMediumBouncy, stiffness = Spring.StiffnessMedium)
    val pop = spring<Float>(dampingRatio = 0.68f, stiffness = 420f)
    val popSize = spring<androidx.compose.ui.unit.IntSize>(dampingRatio = 0.75f, stiffness = 420f)
    val slide = spring<androidx.compose.ui.unit.IntOffset>(dampingRatio = 0.8f, stiffness = 320f)
    val fade = spring<Float>(stiffness = Spring.StiffnessMediumLow)
    /** Swap/reorder of list and grid items (sorting, layout changes). */
    val place = spring<androidx.compose.ui.unit.IntOffset>(dampingRatio = 0.72f, stiffness = 380f)
}
