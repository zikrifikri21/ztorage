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
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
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
fun GlassMenu(backdrop: Backdrop, items: List<MenuItem>?, anchor: Offset, onDismiss: () -> Unit) {
    // keep the last items while the panel shrinks back into its button
    var last by remember { mutableStateOf(items) }
    if (items != null) last = items
    val shown = last ?: return
    val at = anchor
    BoxWithConstraints(Modifier.fillMaxSize().then(if (items != null) Modifier.clickable(remember { noRipple }, null, onClick = onDismiss) else Modifier)) {
        // grows out of its button like the Files menus: edge-aligned to the tapped button, below it, or above it in the lower half
        val above = at.y > constraints.maxHeight / 2f
        val right = at.x > constraints.maxWidth / 2f
        val origin = TransformOrigin(if (right) 1f else 0f, if (above) 1f else 0f)
        val d = LocalDensity.current
        val pad = with(d) { 20.dp.roundToPx() }
        val half = with(d) { 28.dp.roundToPx() }
        val gap = with(d) { 8.dp.roundToPx() }
        AnimatedVisibility(items != null, Modifier.layout { m, c ->
            val p = m.measure(c.copy(minWidth = 0, minHeight = 0))
            layout(p.width, p.height) {
                val x = if (right) at.x + half - p.width else at.x - half
                val y = if (above) at.y - half - gap - p.height else at.y + half + gap
                p.place(x.toInt().coerceIn(pad, (c.maxWidth - p.width - pad).coerceAtLeast(pad)), y.toInt().coerceIn(pad, (c.maxHeight - p.height - pad).coerceAtLeast(pad)))
            }
        }, enter = morphIn(origin), exit = morphOut(origin)) {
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

/** Centered glass dialog panel (scrollable, lifts above the keyboard); tapping outside dismisses. */
@Composable
fun GlassDialogFrame(backdrop: Backdrop, onDismiss: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val shown = remember { MutableTransitionState(false).apply { targetState = true } }
    Box(Modifier.fillMaxSize().imePadding().clickable(remember { noRipple }, null, onClick = onDismiss), contentAlignment = Alignment.Center) {
        AnimatedVisibility(shown, enter = morphIn(TransformOrigin(0.5f, 0.6f))) {
            Column(
                Modifier.padding(28.dp).fillMaxWidth().glass(backdrop, RoundedCornerShape(28.dp), alpha = 0.82f, blur = 24.dp, lens = false)
                    .clickable(remember { noRipple }, null) {}.verticalScroll(rememberScrollState()).padding(24.dp),
                content = content,
            )
        }
    }
}

/** Replaces OutlinedTextField: a rounded tinted box around a BasicTextField. [password] masks the text. */
@Composable
fun GlassField(
    value: String, onChange: (String) -> Unit, hint: String, modifier: Modifier = Modifier,
    password: Boolean = false, focus: FocusRequester? = null, last: Boolean = true, onDone: () -> Unit = {},
) {
    val ink = MaterialTheme.colorScheme.onSurface
    Box(modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(ink.copy(alpha = 0.08f)).padding(horizontal = 16.dp, vertical = 14.dp)) {
        if (value.isEmpty()) Text(hint, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyLarge)
        BasicTextField(
            value, onChange, singleLine = true, cursorBrush = SolidColor(ink),
            textStyle = MaterialTheme.typography.bodyLarge.copy(color = ink),
            visualTransformation = if (password) PasswordVisualTransformation() else VisualTransformation.None,
            keyboardOptions = KeyboardOptions(imeAction = if (last) ImeAction.Done else ImeAction.Next, keyboardType = if (password) KeyboardType.Password else KeyboardType.Text, autoCorrectEnabled = false),
            keyboardActions = KeyboardActions(onDone = { onDone() }),
            modifier = Modifier.fillMaxWidth().then(if (focus != null) Modifier.focusRequester(focus) else Modifier),
        )
    }
}

/** Cancel + confirm pill pair at the bottom of a dialog. [enabled] false dims the confirm button. */
@Composable
fun DialogButtons(confirm: String, onConfirm: () -> Unit, onDismiss: () -> Unit, enabled: Boolean = true, destructive: Boolean = false, modifier: Modifier = Modifier) {
    Row(modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End, verticalAlignment = Alignment.CenterVertically) {
        Text("Cancel", style = MaterialTheme.typography.labelLarge, modifier = Modifier.springClick(onDismiss).clip(CircleShape).padding(horizontal = 18.dp, vertical = 12.dp))
        Text(
            confirm, color = if (destructive) Color.White else Color.Black, style = MaterialTheme.typography.labelLarge,
            modifier = Modifier.padding(start = 8.dp).springClick(onConfirm, enabled = enabled).clip(CircleShape)
                .background((if (destructive) Color(0xFFE5484D) else Lime).copy(alpha = if (enabled) 1f else 0.4f))
                .padding(horizontal = 22.dp, vertical = 12.dp),
        )
    }
}

/** Replaces the stock AlertDialog + OutlinedTextField for "New Folder", rename, ... [initial] pre-fills the text. */
@Composable
fun GlassNameDialog(backdrop: Backdrop, title: String, hint: String, confirm: String, onConfirm: (String) -> Unit, onDismiss: () -> Unit, initial: String = "") {
    var name by remember { mutableStateOf(initial) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    GlassDialogFrame(backdrop, onDismiss) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        GlassField(name, { name = it }, hint, Modifier.padding(top = 18.dp), focus = focus, onDone = { if (name.isNotBlank()) onConfirm(name.trim()) })
        DialogButtons(confirm, { onConfirm(name.trim()) }, onDismiss, enabled = name.isNotBlank(), modifier = Modifier.padding(top = 20.dp))
    }
}

/** Yes/no dialog in the same style. */
@Composable
fun GlassConfirmDialog(backdrop: Backdrop, title: String, message: String, confirm: String, destructive: Boolean, onConfirm: () -> Unit, onDismiss: () -> Unit) =
    GlassDialogFrame(backdrop, onDismiss) {
        Text(title, style = MaterialTheme.typography.titleLarge)
        Text(message, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 10.dp))
        DialogButtons(confirm, onConfirm, onDismiss, destructive = destructive, modifier = Modifier.padding(top = 20.dp))
    }

/** Replaces the stock Snackbar. */
@Composable
fun GlassToast(backdrop: Backdrop, text: String, modifier: Modifier = Modifier) {
    Text(
        text, style = MaterialTheme.typography.labelMedium,
        modifier = modifier.glass(backdrop, CircleShape, alpha = 0.8f, blur = 16.dp, lens = false).padding(horizontal = 20.dp, vertical = 12.dp),
    )
}
