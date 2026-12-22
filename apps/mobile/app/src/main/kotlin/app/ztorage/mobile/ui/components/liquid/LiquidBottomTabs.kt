// Ported from Kyant0/AndroidLiquidGlass (catalog sample, tag 2.0.2), Apache License 2.0, Copyright Kyant.
// https://github.com/Kyant0/AndroidLiquidGlass - see THIRD_PARTY_NOTICES.md.
// Changes: tabs are data (icon drawable + label) drawn with ZIcon, MaterialTheme colours, CircleShape for Capsule.
// Perf for low-end GPUs: the invisible "accent copy" of the tabs (source for the bubble's lens) is a plain tinted row with
// no glass of its own, the bar lens is smaller (12/24dp like Glass.kt) and the bubble lens only runs while it is pressed.
package app.ztorage.mobile.ui.components.liquid

import androidx.annotation.DrawableRes
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.EaseOut
import androidx.compose.animation.core.spring
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.util.fastCoerceIn
import androidx.compose.ui.util.fastRoundToInt
import androidx.compose.ui.util.lerp
import app.ztorage.mobile.ui.components.ZIcon
import com.kyant.backdrop.Backdrop
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberCombinedBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop
import com.kyant.backdrop.drawBackdrop
import com.kyant.backdrop.effects.blur
import com.kyant.backdrop.effects.lens
import com.kyant.backdrop.effects.vibrancy
import com.kyant.backdrop.highlight.Highlight
import com.kyant.backdrop.isRenderEffectSupported
import com.kyant.backdrop.isRuntimeShaderSupported
import com.kyant.backdrop.shadow.InnerShadow
import com.kyant.backdrop.shadow.Shadow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.sign

data class LiquidTab(@DrawableRes val icon: Int, val label: String)

private val LocalTabScale = staticCompositionLocalOf { { 1f } }

/**
 * Glass tab bar with a draggable selection bubble: it stretches with speed, magnifies the tab under it while held, follows
 * the finger with a damped spring and snaps to the nearest tab on release. 3-5 tabs. The bar itself also leans a few dp
 * toward the drag direction (panelOffset). [backdrop] must be a layerBackdrop that is a sibling BELOW this composable.
 */
@Composable
fun LiquidBottomTabs(
    selectedIndex: Int,
    onSelect: (Int) -> Unit,
    backdrop: Backdrop,
    tabs: List<LiquidTab>,
    modifier: Modifier = Modifier,
) {
    val tabsCount = tabs.size
    val accentColor = MaterialTheme.colorScheme.primary
    val contentColor = MaterialTheme.colorScheme.onSurface
    val containerColor = MaterialTheme.colorScheme.surface.copy(alpha = if (isRenderEffectSupported()) 0.62f else 0.92f)
    val isLight = isLightScheme()
    val tabsBackdrop = rememberLayerBackdrop()
    // the finished (blurred, tinted) bar is recorded here so the bubble refracts the glass, not the sharp content behind it
    val barBackdrop = rememberLayerBackdrop()
    val currentOnSelect by rememberUpdatedState(onSelect)

    BoxWithConstraints(modifier, contentAlignment = Alignment.CenterStart) {
        val density = LocalDensity.current
        val tabWidth = with(density) { (constraints.maxWidth.toFloat() - 8f.dp.toPx()) / tabsCount }

        // The whole bar slides a few dp (ease-out, capped) along with the drag, then springs back.
        val offsetAnimation = remember { Animatable(0f) }
        val panelOffset by remember(density) {
            derivedStateOf {
                val fraction = (offsetAnimation.value / constraints.maxWidth).fastCoerceIn(-1f, 1f)
                with(density) { 4f.dp.toPx() * fraction.sign * EaseOut.transform(abs(fraction)) }
            }
        }

        val isLtr = LocalLayoutDirection.current == LayoutDirection.Ltr
        val animationScope = rememberCoroutineScope()
        var currentIndex by remember { mutableIntStateOf(selectedIndex) }
        val dampedDragAnimation = remember(animationScope, tabsCount) {
            DampedDragAnimation(
                animationScope = animationScope,
                initialValue = selectedIndex.toFloat(),
                valueRange = 0f..(tabsCount - 1).toFloat(),
                visibilityThreshold = 0.001f,
                initialScale = 1f,
                pressedScale = 78f / 56f,
                onDragStarted = {},
                onDragStopped = {
                    val targetIndex = targetValue.fastRoundToInt().fastCoerceIn(0, tabsCount - 1)
                    currentIndex = targetIndex
                    animateToValue(targetIndex.toFloat())
                    animationScope.launch { offsetAnimation.animateTo(0f, spring(1f, 300f, 0.5f)) }
                },
                onDrag = { _, dragAmount ->
                    updateValue(
                        (targetValue + dragAmount.x / tabWidth * if (isLtr) 1f else -1f)
                            .fastCoerceIn(0f, (tabsCount - 1).toFloat())
                    )
                    animationScope.launch { offsetAnimation.snapTo(offsetAnimation.value + dragAmount.x) }
                },
            )
        }
        LaunchedEffect(selectedIndex) { currentIndex = selectedIndex } // external selection (e.g. back stack)
        LaunchedEffect(dampedDragAnimation) {
            snapshotFlow { currentIndex }.drop(1).collectLatest { index ->
                dampedDragAnimation.animateToValue(index.toFloat())
                currentOnSelect(index)
            }
        }

        val interactiveHighlight = remember(animationScope) {
            InteractiveHighlight(
                animationScope = animationScope,
                position = { size, _ ->
                    Offset(
                        if (isLtr) (dampedDragAnimation.value + 0.5f) * tabWidth + panelOffset
                        else size.width - (dampedDragAnimation.value + 0.5f) * tabWidth + panelOffset,
                        size.height / 2f,
                    )
                },
            )
        }

        val tabsContent: @Composable RowScope.() -> Unit = {
            tabs.forEachIndexed { i, tab ->
                val scale = LocalTabScale.current
                Column(
                    Modifier
                        .clip(CircleShape)
                        .clickable(interactionSource = null, indication = null, role = Role.Tab) { currentIndex = i }
                        .fillMaxHeight()
                        .weight(1f)
                        .graphicsLayer { scaleX = scale(); scaleY = scale() },
                    verticalArrangement = Arrangement.spacedBy(2f.dp, Alignment.CenterVertically),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    ZIcon(tab.icon, size = 22.dp)
                    Text(tab.label, fontSize = 10.sp, fontWeight = FontWeight.Medium, maxLines = 1, color = LocalContentColor.current)
                }
            }
        }

        // 1) the visible glass bar with normal-coloured tabs
        CompositionLocalProvider(LocalContentColor provides contentColor) {
            Row(
                Modifier
                    .graphicsLayer { translationX = panelOffset }
                    .layerBackdrop(barBackdrop)
                    .drawBackdrop(
                        backdrop = backdrop,
                        shape = { CircleShape },
                        effects = {
                            vibrancy()
                            blur(14f.dp.toPx())
                            if (isRuntimeShaderSupported()) lens(12f.dp.toPx(), 24f.dp.toPx())
                        },
                        layerBlock = {
                            // bar swells by 16dp while the bubble is held
                            val scale = lerp(1f, 1f + 16f.dp.toPx() / size.width, dampedDragAnimation.pressProgress)
                            scaleX = scale
                            scaleY = scale
                        },
                        onDrawSurface = { drawRect(containerColor) },
                    )
                    .then(interactiveHighlight.modifier)
                    .height(64f.dp)
                    .fillMaxWidth()
                    .padding(4f.dp),
                content = {},
            )
            // Normal-coloured tabs sit ABOVE the recorded glass. They used to be recorded with it, so while the bubble was held it
            // magnified these and the accent copy together: every icon and label showed twice at slightly different scales.
            Row(
                Modifier
                    .graphicsLayer {
                        translationX = panelOffset
                        val scale = lerp(1f, 1f + 16f.dp.toPx() / size.width, dampedDragAnimation.pressProgress)
                        scaleX = scale
                        scaleY = scale
                    }
                    .drawWithContent {
                        // while the bubble is held it shows its own (accent, magnified) copy of the tabs; the plain ones must not show through it
                        if (dampedDragAnimation.pressProgress < 0.01f) return@drawWithContent drawContent()
                        val w = tabWidth * dampedDragAnimation.scaleX
                        val h = 56f.dp.toPx() * dampedDragAnimation.scaleY
                        val cx = if (isLtr) 4f.dp.toPx() + (dampedDragAnimation.value + 0.5f) * tabWidth else size.width - 4f.dp.toPx() - (dampedDragAnimation.value + 0.5f) * tabWidth
                        val hole = Path().apply { addRoundRect(RoundRect(cx - w / 2, size.height / 2 - h / 2, cx + w / 2, size.height / 2 + h / 2, CornerRadius(h / 2))) }
                        clipPath(hole, ClipOp.Difference) { this@drawWithContent.drawContent() }
                    }
                    .height(64f.dp)
                    .fillMaxWidth()
                    .padding(4f.dp),
                verticalAlignment = Alignment.CenterVertically,
                content = tabsContent,
            )
        }

        // 2) invisible accent-coloured copy: only a backdrop source the bubble magnifies; scaled up while pressed
        CompositionLocalProvider(LocalTabScale provides { lerp(1f, 1.2f, dampedDragAnimation.pressProgress) }) {
            Row(
                Modifier
                    .clearAndSetSemantics {}
                    .alpha(0f)
                    .layerBackdrop(tabsBackdrop)
                    .graphicsLayer { translationX = panelOffset }
                    .height(56f.dp)
                    .fillMaxWidth()
                    .padding(horizontal = 4f.dp)
                    .graphicsLayer(colorFilter = ColorFilter.tint(accentColor)),
                verticalAlignment = Alignment.CenterVertically,
                content = tabsContent,
            )
        }

        // 3) the selection bubble
        Box(
            Modifier
                .padding(horizontal = 4f.dp)
                .graphicsLayer {
                    translationX =
                        if (isLtr) dampedDragAnimation.value * tabWidth + panelOffset
                        else size.width - (dampedDragAnimation.value + 1f) * tabWidth + panelOffset
                }
                .then(interactiveHighlight.gestureModifier)
                .then(dampedDragAnimation.modifier)
                .drawBackdrop(
                    backdrop = rememberCombinedBackdrop(barBackdrop, tabsBackdrop),
                    shape = { CircleShape },
                    effects = {
                        val progress = dampedDragAnimation.pressProgress
                        // a little refraction at rest so the selected pill always reads as liquid glass; full lens + colour fringing while held
                        if (isRuntimeShaderSupported())
                            lens(lerp(5f, 10f, progress).dp.toPx(), lerp(10f, 14f, progress).dp.toPx(), chromaticAberration = progress > 0.001f)
                    },
                    highlight = { Highlight.Default.copy(alpha = lerp(0.7f, 1f, dampedDragAnimation.pressProgress)) },
                    shadow = { Shadow(alpha = 0.25f + 0.75f * dampedDragAnimation.pressProgress) },
                    innerShadow = {
                        val progress = dampedDragAnimation.pressProgress
                        InnerShadow(radius = 4f.dp + 4f.dp * progress, alpha = 0.35f + 0.65f * progress)
                    },
                    layerBlock = {
                        scaleX = dampedDragAnimation.scaleX
                        scaleY = dampedDragAnimation.scaleY
                        // stretch along the motion, squash across it
                        val velocity = dampedDragAnimation.velocity / 10f
                        scaleX /= 1f - (velocity * 0.75f).fastCoerceIn(-0.2f, 0.2f)
                        scaleY *= 1f - (velocity * 0.25f).fastCoerceIn(-0.2f, 0.2f)
                    },
                    onDrawSurface = {
                        val progress = dampedDragAnimation.pressProgress
                        drawRect(if (isLight) Color.Black.copy(0.1f) else Color.White.copy(0.1f), alpha = 1f - progress)
                        drawRect(Color.Black.copy(alpha = 0.03f * progress))
                    },
                )
                .height(56f.dp)
                .fillMaxWidth(1f / tabsCount)
        )
    }
}
