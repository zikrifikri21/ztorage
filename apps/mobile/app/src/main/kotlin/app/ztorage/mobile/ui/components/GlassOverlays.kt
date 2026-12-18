package app.ztorage.mobile.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.ui.unit.Dp
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.ui.unit.dp
import app.ztorage.mobile.ui.theme.Lime
import com.kyant.backdrop.Backdrop

/** One row of a [GlassMenu]. */
class MenuItem(val label: String, val checked: Boolean = false, val onClick: () -> Unit)

private val noRipple get() = MutableInteractionSource()

/** Springy "grow out of its origin" transition shared by the menu, dialog and toast. */
fun morphIn(origin: TransformOrigin) = scaleIn(Motion.pop, initialScale = 0.2f, transformOrigin = origin) + fadeIn(Motion.fade)
fun morphOut(origin: TransformOrigin) = scaleOut(Motion.pop, targetScale = 0.2f, transformOrigin = origin) + fadeOut(Motion.fade)

/** Replaces the stock dropdown: a liquid-glass panel drawn in the root layer (a popup window cannot sample the backdrop). */
@Composable
fun GlassMenu(backdrop: Backdrop, items: List<MenuItem>?, top: Dp, onDismiss: () -> Unit) {
    // keep the last items while the panel shrinks back into its button
    var last by remember { mutableStateOf(items) }
    if (items != null) last = items
    val shown = last ?: return
    Box(Modifier.fillMaxSize().then(if (items != null) Modifier.clickable(remember { noRipple }, null, onClick = onDismiss) else Modifier)) {
        AnimatedVisibility(items != null, Modifier.align(Alignment.TopEnd).padding(top = top, end = 20.dp), enter = morphIn(TransformOrigin(1f, 0f)), exit = morphOut(TransformOrigin(1f, 0f))) {
        Column(
            Modifier.width(IntrinsicSize.Max).widthIn(min = 200.dp).glass(backdrop, RoundedCornerShape(22.dp), alpha = 0.78f, blur = 20.dp, lens = false).padding(vertical = 8.dp),
        ) {
            shown.forEach { i ->
                Row(
                    Modifier.fillMaxWidth().springClick({ onDismiss(); i.onClick() }, pressedScale = 0.97f).padding(horizontal = 18.dp, vertical = 13.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(i.label, style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
                    if (i.checked) Text("✓", color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(start = 16.dp))
                }
            }
        }
        }
    }
}

/** Replaces the stock AlertDialog + OutlinedTextField for "New Folder". */
@Composable
fun GlassNameDialog(backdrop: Backdrop, title: String, hint: String, confirm: String, onConfirm: (String) -> Unit, onDismiss: () -> Unit) {
    var name by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    val ink = MaterialTheme.colorScheme.onSurface
    val shown = remember { MutableTransitionState(false).apply { targetState = true } }
    Box(Modifier.fillMaxSize().clickable(remember { noRipple }, null, onClick = onDismiss), contentAlignment = Alignment.Center) {
        AnimatedVisibility(shown, enter = morphIn(TransformOrigin(0.5f, 0.6f))) {
        Column(
            Modifier.padding(28.dp).fillMaxWidth().glass(backdrop, RoundedCornerShape(28.dp), alpha = 0.82f, blur = 24.dp, lens = false)
                .clickable(remember { noRipple }, null) {}.padding(24.dp),
        ) {
            Text(title, style = MaterialTheme.typography.titleLarge)
            Box(
                Modifier.padding(top = 18.dp).fillMaxWidth().clip(RoundedCornerShape(16.dp))
                    .background(ink.copy(alpha = 0.08f)).padding(horizontal = 16.dp, vertical = 14.dp),
            ) {
                if (name.isEmpty()) Text(hint, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
                BasicTextField(
                    name, { name = it }, singleLine = true, cursorBrush = SolidColor(ink),
                    textStyle = MaterialTheme.typography.bodyLarge.copy(color = ink),
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { if (name.isNotBlank()) onConfirm(name.trim()) }),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
            }
            Row(Modifier.padding(top = 20.dp).fillMaxWidth(), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
                Text("Cancel", style = MaterialTheme.typography.labelLarge, modifier = Modifier.springClick(onDismiss).clip(CircleShape).padding(horizontal = 18.dp, vertical = 12.dp))
                Text(
                    confirm, color = Color.Black, style = MaterialTheme.typography.labelLarge,
                    modifier = Modifier.padding(start = 8.dp).springClick({ onConfirm(name.trim()) }, enabled = name.isNotBlank()).clip(CircleShape).background(Lime.copy(alpha = if (name.isBlank()) 0.4f else 1f))
                        .padding(horizontal = 22.dp, vertical = 12.dp),
                )
            }
        }
        }
    }
}

/** Replaces the stock Snackbar. */
@Composable
fun GlassToast(backdrop: Backdrop, text: String, modifier: Modifier = Modifier) {
    Text(
        text, style = MaterialTheme.typography.labelMedium,
        modifier = modifier.glass(backdrop, CircleShape, alpha = 0.8f, blur = 16.dp, lens = false).padding(horizontal = 20.dp, vertical = 12.dp),
    )
}
