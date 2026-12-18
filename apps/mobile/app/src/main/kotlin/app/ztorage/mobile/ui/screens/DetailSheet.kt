package app.ztorage.mobile.ui.screens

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
    Column(
        modifier
            .fillMaxWidth()
            .glass(backdrop, shape, alpha = 0.9f, blur = 24.dp, lens = false)
            .clickable(enabled = false) {}
            .windowInsetsPadding(WindowInsets.navigationBars)
            .padding(horizontal = 24.dp, vertical = 20.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text("Detail Folders", style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
            Box(Modifier.size(32.dp).clip(CircleShape).clickable(onClick = onClose), contentAlignment = Alignment.Center) {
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
