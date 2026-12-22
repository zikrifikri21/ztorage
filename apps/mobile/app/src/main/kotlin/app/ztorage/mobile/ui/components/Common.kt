package app.ztorage.mobile.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import app.ztorage.mobile.R
import app.ztorage.mobile.data.FileItem

@Composable
fun ZIcon(@DrawableRes id: Int, modifier: Modifier = Modifier, tint: Color = LocalContentColor.current, size: Dp = 22.dp) =
    Icon(painterResource(id), contentDescription = null, modifier = modifier.size(size), tint = tint)

/** Rounded tile with a file glyph, tinted by extension (docx blue, xlsx green, ...). */
@Composable
fun FileTile(item: FileItem, modifier: Modifier = Modifier, size: Dp = 44.dp, thumb: java.io.File? = null) {
    val color = extColor(item.extension)
    Box(
        modifier.size(size).clip(RoundedCornerShape(12.dp)).background(color.copy(alpha = 0.14f)),
        contentAlignment = Alignment.Center,
    ) {
        val icon: @Composable () -> Unit = { ZIcon(extIcon(item.extension), tint = color, size = size * 0.5f) }
        if (thumb != null && hasThumb(item.extension)) FileThumb(thumb, item.extension, with(androidx.compose.ui.platform.LocalDensity.current) { size.roundToPx() }, Modifier.size(size), icon) else icon()
    }
}

fun extColor(ext: String) = when (ext.lowercase()) {
    "doc", "docx" -> Color(0xFF2B6CE6)
    "xls", "xlsx", "csv" -> Color(0xFF1E9E5A)
    "pdf" -> Color(0xFFE5484D)
    "png", "jpg", "jpeg", "gif", "webp" -> Color(0xFFE8892B)
    "mov", "mp4", "mkv" -> Color(0xFF7A3FE0)
    "mp3", "wav", "flac" -> Color(0xFFD6409F)
    "zip", "rar", "7z" -> Color(0xFF8A929C)
    else -> Color(0xFF5B6670)
}

@DrawableRes
fun extIcon(ext: String) = when (ext.lowercase()) {
    "png", "jpg", "jpeg", "gif", "webp" -> R.drawable.ic_image
    "mov", "mp4", "mkv" -> R.drawable.ic_video
    "mp3", "wav", "flac" -> R.drawable.ic_audio
    "zip", "rar", "7z" -> R.drawable.ic_file_zip
    else -> R.drawable.ic_file
}

fun formatSize(bytes: Long, decimals: Int = 1): String {
    val units = arrayOf("B", "KB", "MB", "GB", "TB")
    var v = bytes.toDouble()
    var i = 0
    while (v >= 1000 && i < units.lastIndex) { v /= 1000; i++ }
    return if (i == 0) "$bytes B" else "${"%.${decimals}f".format(v)} ${units[i]}"
}

fun timeAgo(millis: Long, now: Long = System.currentTimeMillis()): String {
    val m = (now - millis) / 60_000
    return when {
        m < 1 -> "just now"
        m < 60 -> "$m min ago"
        m < 60 * 24 -> "${m / 60} h ago"
        else -> "${m / 1440} d ago"
    }
}

/** iOS-style segmented control: the selection pill springs between options. */
@Composable
fun <T> Segmented(options: List<Pair<T, String>>, selected: T, onSelect: (T) -> Unit, modifier: Modifier = Modifier) {
    val ink = MaterialTheme.colorScheme.onSurface
    val idx = options.indexOfFirst { it.first == selected }.coerceAtLeast(0)
    BoxWithConstraints(modifier.fillMaxWidth().clip(CircleShape).background(ink.copy(alpha = 0.08f)).padding(3.dp)) {
        val w = maxWidth / options.size
        val x by animateDpAsState(w * idx, spring(dampingRatio = 0.7f, stiffness = 420f), label = "seg")
        Box(Modifier.offset(x).width(w).height(36.dp).clip(CircleShape).background(MaterialTheme.colorScheme.surface))
        Row {
            options.forEach { (v, label) ->
                Box(Modifier.width(w).height(36.dp).springClick({ onSelect(v) }, pressedScale = 0.96f), contentAlignment = Alignment.Center) {
                    Text(label, style = MaterialTheme.typography.labelLarge, color = if (v == selected) ink else MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}
