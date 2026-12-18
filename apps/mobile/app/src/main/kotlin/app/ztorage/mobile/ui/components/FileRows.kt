package app.ztorage.mobile.ui.components

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import app.ztorage.mobile.R
import app.ztorage.mobile.data.FileItem
import app.ztorage.mobile.ui.theme.FolderBlue

/** Check badge that springs in when [selected]. */
@Composable
fun SelectBadge(selected: Boolean, modifier: Modifier = Modifier) {
    val s by animateFloatAsState(if (selected) 1f else 0f, Motion.pop, label = "badge")
    if (s > 0.01f) Box(
        modifier.size(22.dp).graphicsLayer { scaleX = s; scaleY = s }.clip(CircleShape).background(MaterialTheme.colorScheme.primary),
        contentAlignment = Alignment.Center,
    ) { ZIcon(R.drawable.ic_check, tint = MaterialTheme.colorScheme.onPrimary, size = 14.dp) }
}

/** Tap target for a file/folder: spring press, springy shrink + tint + check badge while selected. */
@Composable
fun Selectable(
    selected: Boolean,
    modifier: Modifier,
    onClick: () -> Unit,
    onLongClick: () -> Unit,
    badge: Alignment = Alignment.TopEnd,
    content: @Composable BoxScope.() -> Unit,
) {
    val scale by animateFloatAsState(if (selected) 0.95f else 1f, Motion.press, label = "sel")
    val tint by animateColorAsState(MaterialTheme.colorScheme.primary.copy(alpha = if (selected) 0.14f else 0f), spring(stiffness = Spring.StiffnessMediumLow), label = "tint")
    Box(modifier.springClick(onClick, onLongClick).graphicsLayer { scaleX = scale; scaleY = scale }.clip(RoundedCornerShape(16.dp)).background(tint)) {
        content()
        SelectBadge(selected, Modifier.align(badge).padding(6.dp))
    }
}

/** List row: icon tile, name, [sub] line and an optional [trailing] control. */
@Composable
fun FileRow(
    item: FileItem,
    sub: String,
    modifier: Modifier = Modifier,
    selected: Boolean = false,
    onClick: () -> Unit,
    onLongClick: () -> Unit = {},
    trailing: (@Composable () -> Unit)? = null,
) {
    Selectable(selected, modifier.fillMaxWidth().padding(horizontal = 12.dp), onClick, onLongClick, Alignment.CenterEnd) {
        Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            if (item.isDir) Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) { ZIcon(R.drawable.ic_folder, tint = FolderBlue, size = 26.dp) }
            else FileTile(item)
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(item.name, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            trailing?.invoke()
        }
    }
}

/** "1.2 MB • PDF • 3 d ago" for files, "5 files" for folders. */
fun FileItem.subtitle() =
    if (isDir) (if (childCount == 0) "Empty" else if (childCount == 1) "1 file" else "$childCount files")
    else "${formatSize(size)} • ${extension.uppercase().ifEmpty { "FILE" }} • ${timeAgo(modified)}"
