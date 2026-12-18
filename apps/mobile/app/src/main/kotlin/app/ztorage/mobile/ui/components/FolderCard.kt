package app.ztorage.mobile.ui.components

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.rotate
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.ztorage.mobile.ui.theme.FolderBlue

const val FolderAspect = 1.18f

/** Stack-folder card ported from the desktop `paint_folder`: back panel + tab, up to 3 papers, lighter front panel. */
@Composable
fun FolderCard(
    name: String,
    subtitle: String,
    papers: Int,
    modifier: Modifier = Modifier,
    color: Color = FolderBlue,
    compact: Boolean = false,
) {
    Box(modifier.fillMaxWidth().aspectRatio(FolderAspect)) {
        Canvas(Modifier.matchParentSize()) { drawFolder(color, papers) }
        Column(
            Modifier.align(Alignment.BottomStart).padding(start = 12.dp, end = 12.dp, bottom = if (compact) 8.dp else 12.dp),
        ) {
            Text(name, color = Color.White, fontSize = if (compact) 12.sp else 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(subtitle, color = Color.White.copy(alpha = 0.88f), fontSize = if (compact) 10.sp else 12.sp, maxLines = 1)
        }
    }
}

private fun DrawScope.drawFolder(color: Color, papers: Int) {
    val w = size.width
    val h = size.height
    val r = 14.dp.toPx()
    val backTop = h * 0.09f
    val backH = h - 16.dp.toPx().coerceAtMost(h * 0.2f) - backTop
    // Tab, then the back panel (square bottom corners: the front panel covers them).
    drawRoundRect(color, Offset(0f, backTop - backH * 0.1f), Size(w * 0.4f, backH * 0.14f + r), CornerRadius(9.dp.toPx()))
    drawRoundRect(color, Offset(0f, backTop), Size(w, backH), CornerRadius(r))

    val pw = w * 0.64f
    val ph = h * 0.60f
    val cx = w * 0.16f + pw / 2
    val cy = h * 0.15f + ph / 2
    // (dx fraction of paper width, dy fraction of paper height, angle) and the minimum paper count that shows it.
    val specs = listOf(Triple(-0.08f, 0.06f, -7f) to 2, Triple(0f, 0f, 0f) to 1, Triple(0.10f, 0.04f, 6f) to 3)
    specs.forEach { (s, min) ->
        if (papers < min) return@forEach
        val c = Offset(cx + s.first * pw, cy + s.second * ph)
        rotate(s.third, pivot = c) {
            val tl = Offset(c.x - pw / 2, c.y - ph / 2)
            drawRoundRect(Color.Black.copy(alpha = 0.14f), tl + Offset(0f, 2.dp.toPx()), Size(pw, ph), CornerRadius(3.dp.toPx()))
            drawRoundRect(Color.White, tl, Size(pw, ph), CornerRadius(3.dp.toPx()))
            val line = Color(0xFFE1E1E1)
            val sw = 3.dp.toPx()
            drawLine(line, tl + Offset(10.dp.toPx(), 20.dp.toPx()), tl + Offset(pw * 0.65f, 20.dp.toPx()), sw)
            drawLine(line, tl + Offset(10.dp.toPx(), 29.dp.toPx()), tl + Offset(pw * 0.45f, 29.dp.toPx()), sw)
        }
    }

    val frontTop = h * 0.36f
    drawRoundRect(lerp(color, Color.White, 0.22f), Offset(0f, frontTop), Size(w, h - frontTop), CornerRadius(r))
    drawLine(Color.White.copy(alpha = 0.47f), Offset(10.dp.toPx(), frontTop + 0.5f), Offset(w - 10.dp.toPx(), frontTop + 0.5f), 1.dp.toPx())
}

/** The folder drawing alone, without text (detail sheet). */
@Composable
fun FolderGlyph(modifier: Modifier, papers: Int = 3, color: Color = FolderBlue) =
    Canvas(modifier) { drawFolder(color, papers) }
