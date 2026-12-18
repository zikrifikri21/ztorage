package app.ztorage.mobile.ui.screens

import app.ztorage.mobile.ui.components.springClick
import app.ztorage.mobile.ui.components.Motion
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import app.ztorage.mobile.R
import app.ztorage.mobile.data.Category
import app.ztorage.mobile.data.FileItem
import app.ztorage.mobile.data.Repository
import app.ztorage.mobile.data.StorageRepository
import app.ztorage.mobile.data.StorageUsage
import app.ztorage.mobile.ui.components.FileTile
import app.ztorage.mobile.ui.components.FolderCard
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.formatSize
import app.ztorage.mobile.ui.components.timeAgo
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn

data class HomeUi(val usage: StorageUsage, val folders: List<FileItem>, val recent: List<FileItem>)

class HomeViewModel(repo: StorageRepository) : ViewModel() {
    val state: StateFlow<HomeUi?> = repo.version
        .map { HomeUi(repo.usage(), repo.folders(), repo.recent()) }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)
}

private val categoryColor = mapOf(
    Category.Documents to Color(0xFF3B1FBF),
    Category.Videos to Color(0xFF7A2EE6),
    Category.Messages to Color(0xFF8CCBF5),
    Category.Photos to Color(0xFF0E9BF4),
    Category.Musics to Color(0xFFD4F23A),
    Category.Other to Color(0xFFB4D65A),
)

@Composable
fun HomeScreen(
    padding: PaddingValues,
    onOpenFolder: (String) -> Unit,
    onOpenFile: (String) -> Unit,
    onShowDetail: (String) -> Unit,
    onMessage: (String) -> Unit,
) {
    val vm: HomeViewModel = viewModel(factory = viewModelFactory { initializer { HomeViewModel(Repository.storage) } })
    val ui by vm.state.collectAsState()
    val data = ui ?: return
    LazyColumn(
        contentPadding = padding,
        verticalArrangement = Arrangement.spacedBy(14.dp),
        modifier = Modifier.background(MaterialTheme.colorScheme.background),
    ) {
        item { StorageCard(data.usage, onDetails = { onMessage("Storage details are coming soon") }) }
        item { SectionHeader("Folders", onSeeMore = { onOpenFolder("/") }) }
        item {
            Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                data.folders.forEach { f ->
                    Box(
                        Modifier.weight(1f).springClick({ onOpenFolder(f.path) }, onLongClick = { onShowDetail(f.path) }).clip(RoundedCornerShape(14.dp)),
                    ) { FolderCard(f.name, if (f.childCount == 0) "Empty" else if (f.childCount == 1) "1 file" else "${f.childCount} files", papers = minOf(3, f.childCount)) }
                }
            }
        }
        item { SectionHeader("Recently Modified", onSeeMore = { onOpenFolder("/") }) }
        items(data.recent, key = { it.path }) { RecentRow(it, Modifier.animateItem(placementSpec = Motion.place), onClick = { onOpenFile(it.path) }, onMore = { onMessage("File actions are coming soon") }) }
    }
}

@Composable
private fun SectionHeader(title: String, onSeeMore: () -> Unit) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(top = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(title, style = MaterialTheme.typography.titleMedium, modifier = Modifier.weight(1f))
        Row(Modifier.springClick(onSeeMore), verticalAlignment = Alignment.CenterVertically) {
            Text("See More", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            ZIcon(R.drawable.ic_arrow_up_right, tint = MaterialTheme.colorScheme.onSurfaceVariant, size = 12.dp, modifier = Modifier.padding(start = 2.dp))
        }
    }
}

@Composable
private fun StorageCard(usage: StorageUsage, onDetails: () -> Unit) {
    val line = MaterialTheme.colorScheme.outlineVariant
    Surface(
        Modifier.padding(horizontal = 20.dp).fillMaxWidth(),
        shape = RoundedCornerShape(20.dp),
        color = MaterialTheme.colorScheme.surface,
        border = BorderStroke(1.dp, line),
    ) {
        Column(Modifier.padding(16.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("Storage", style = MaterialTheme.typography.labelLarge, modifier = Modifier.weight(1f))
                Text(
                    "Details",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.springClick(onDetails).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant).padding(horizontal = 14.dp, vertical = 7.dp),
                )
            }
            Row(Modifier.padding(top = 10.dp), verticalAlignment = Alignment.Bottom) {
                Text("${usage.used / 1_000_000_000}", fontSize = 34.sp, fontWeight = FontWeight.SemiBold, lineHeight = 38.sp)
                Text(
                    " of ${usage.total / 1_000_000_000} GB used",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(bottom = 5.dp),
                )
            }
            Row(Modifier.padding(top = 12.dp).fillMaxWidth().height(10.dp).clip(CircleShape).background(line)) {
                usage.slices.filter { it.bytes > 0 }.forEach { s ->
                    Box(Modifier.weight(s.bytes.toFloat()).height(10.dp).background(categoryColor.getValue(s.category)))
                }
                Spacer(Modifier.weight((usage.total - usage.used).coerceAtLeast(1).toFloat()))
            }
            Column(Modifier.padding(top = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                usage.slices.chunked(3).forEach { row ->
                    Row { row.forEach { s -> Legend(s.category, Modifier.weight(1f)) } }
                }
            }
        }
    }
}

@Composable
private fun Legend(c: Category, modifier: Modifier) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically) {
        ZIcon(R.drawable.ic_folder, tint = categoryColor.getValue(c), size = 14.dp)
        Text(c.name, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 6.dp))
    }
}

@Composable
private fun RecentRow(f: FileItem, modifier: Modifier, onClick: () -> Unit, onMore: () -> Unit) {
    Surface(
        modifier.padding(horizontal = 20.dp).fillMaxWidth().springClick(onClick),
        shape = RoundedCornerShape(16.dp),
        color = MaterialTheme.colorScheme.surface,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
    ) {
        Row(Modifier.padding(12.dp), verticalAlignment = Alignment.CenterVertically) {
            FileTile(f)
            Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                Text(f.name, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text("${formatSize(f.size)} • ${f.extension.uppercase()}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text("Modified ${timeAgo(f.modified)}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f))
            }
            Box(Modifier.size(36.dp).springClick(onMore).clip(CircleShape), contentAlignment = Alignment.Center) {
                ZIcon(R.drawable.ic_more_horizontal, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}
