package app.ztorage.mobile.ui.components

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.draw.clip
import androidx.compose.runtime.State
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** One shared pulse so every placeholder on screen breathes in sync. */
@Composable
private fun pulse(): State<Float> =
    rememberInfiniteTransition(label = "skeleton").animateFloat(0.05f, 0.14f, infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Reverse), label = "pulse")

/** A placeholder block. */
@Composable
fun Bone(modifier: Modifier = Modifier, shape: Shape = RoundedCornerShape(10.dp)) {
    val a = pulse()
    val ink = MaterialTheme.colorScheme.onSurface
    Box(modifier.clip(shape).drawBehind { drawRect(ink.copy(alpha = a.value)) }) // read in the draw phase: no recomposition per frame
}

/** Placeholder for a list row: icon tile + two text lines. */
@Composable
fun SkeletonRow(modifier: Modifier = Modifier) =
    Row(modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Bone(Modifier.size(44.dp), RoundedCornerShape(14.dp))
        Column(Modifier.padding(start = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Bone(Modifier.width(150.dp).height(14.dp))
            Bone(Modifier.width(90.dp).height(11.dp))
        }
    }

@Composable
fun SkeletonRows(count: Int = 8, modifier: Modifier = Modifier) = Column(modifier) { repeat(count) { SkeletonRow() } }

/** Placeholder for a 3-column grid of tiles. */
@Composable
fun SkeletonGrid(rows: Int = 3, modifier: Modifier = Modifier) =
    Column(modifier.padding(horizontal = 10.dp), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        repeat(rows) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                repeat(3) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Bone(Modifier.fillMaxWidth().height(110.dp), RoundedCornerShape(20.dp))
                        Bone(Modifier.width(70.dp).height(13.dp)); Bone(Modifier.width(44.dp).height(10.dp))
                    }
                }
            }
        }
    }

/** Placeholder for the Home screen: title, storage card, folder cards, recent rows. */
@Composable
fun SkeletonHome(padding: PaddingValues) =
    Column(Modifier.fillMaxSize().padding(padding), verticalArrangement = Arrangement.spacedBy(16.dp)) {
        Bone(Modifier.padding(horizontal = 20.dp).width(160.dp).height(30.dp))
        Bone(Modifier.padding(horizontal = 20.dp).fillMaxWidth().height(170.dp), RoundedCornerShape(28.dp))
        Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Bone(Modifier.weight(1f).height(120.dp), RoundedCornerShape(24.dp)); Bone(Modifier.weight(1f).height(120.dp), RoundedCornerShape(24.dp))
        }
        SkeletonRows(4)
    }
