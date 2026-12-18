package app.ztorage.mobile.ui.screens

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.offset
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.unit.IntOffset
import kotlinx.coroutines.launch
import kotlin.math.roundToInt
import app.ztorage.mobile.ui.components.springClick
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import app.ztorage.mobile.R
import app.ztorage.mobile.data.FolderDetail
import app.ztorage.mobile.ui.components.FolderGlyph
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.formatSize
import app.ztorage.mobile.ui.components.glass
import com.kyant.backdrop.Backdrop
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/** "Detail Folders" bottom sheet: a glass surface over the (dimmed, blurred) screen. */
@Composable
fun DetailSheet(d: FolderDetail, backdrop: Backdrop, onClose: () -> Unit, modifier: Modifier = Modifier) {
    val shape = RoundedCornerShape(topStart = 28.dp, topEnd = 28.dp)
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val scope = rememberCoroutineScope()
    val drop = remember { Animatable(0f) }
    Column(
        modifier
            .offset { IntOffset(0, drop.value.roundToInt()) }
            .draggable(
                rememberDraggableState { d -> scope.launch { drop.snapTo((drop.value + d).coerceAtLeast(0f)) } },
                Orientation.Vertical,
                // fling down or pull past a third of the sheet to close, otherwise spring back
                onDragStopped = { v -> if (drop.value > 220f || v > 1800f) onClose() else drop.animateTo(0f, spring(0.7f, 400f), v) },
            )
            .fillMaxWidth()
            .glass(backdrop, shape, alpha = 0.9f, blur = 24.dp, lens = false)
            .clickable(enabled = false) {}
            .windowInsetsPadding(WindowInsets.navigationBars)
            .padding(horizontal = 24.dp, vertical = 20.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Detail Folders", style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
            Box(Modifier.size(32.dp).springClick(onClose).clip(CircleShape), contentAlignment = Alignment.Center) {
                ZIcon(R.drawable.ic_close, size = 18.dp)
            }
        }
        FolderGlyph(Modifier.padding(top = 18.dp).size(width = 64.dp, height = 54.dp))
        Text(d.name, style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 14.dp))
        Text(formatSize(d.size, 2), style = MaterialTheme.typography.bodyLarge, modifier = Modifier.padding(top = 4.dp))
        Text("${d.folderCount} Folders • ${d.fileCount} Files", style = MaterialTheme.typography.bodyMedium, color = muted)
        Text(
            "Last Updated on " + SimpleDateFormat("d MMMM yyyy", Locale.getDefault()).format(Date(d.modified)),
            style = MaterialTheme.typography.bodySmall,
            color = muted,
            modifier = Modifier.padding(top = 18.dp, bottom = 90.dp),
        )
    }
}
