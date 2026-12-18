package app.ztorage.mobile.ui.screens

import app.ztorage.mobile.ui.components.springClick
import app.ztorage.mobile.ui.components.Motion
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import app.ztorage.mobile.ui.components.MenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import app.ztorage.mobile.R
import app.ztorage.mobile.data.FileItem
import app.ztorage.mobile.data.FolderListing
import app.ztorage.mobile.data.Repository
import app.ztorage.mobile.data.StorageRepository
import app.ztorage.mobile.ui.components.FileTile
import app.ztorage.mobile.ui.components.FolderCard
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.extColor
import app.ztorage.mobile.ui.components.formatSize
import app.ztorage.mobile.ui.components.timeAgo
import app.ztorage.mobile.ui.theme.FolderBlue
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update

enum class SortBy { Name, Size, Modified }

data class FolderUi(
    val listing: FolderListing,
    val sortBy: SortBy,
    val ascending: Boolean,
    val grid: Boolean,
)

class FolderViewModel(repo: StorageRepository, path: String) : ViewModel() {
    private val sort = MutableStateFlow(SortBy.Name to true)
    private val grid = MutableStateFlow(true)

    val state: StateFlow<FolderUi?> = combine(repo.version.map { repo.list(path) }, sort, grid) { l, (by, asc), g ->
        FolderUi(l.copy(folders = l.folders.sorted(by, asc), files = l.files.sorted(by, asc)), by, asc, g)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)

    fun sortBy(by: SortBy) = sort.update { (_, asc) -> by to asc }
    fun setAscending(asc: Boolean) = sort.update { (by, _) -> by to asc }
    fun toggleGrid(g: Boolean) { grid.value = g }

    private fun List<FileItem>.sorted(by: SortBy, asc: Boolean): List<FileItem> {
        val s = when (by) {
            SortBy.Name -> sortedBy { it.name.lowercase() }
            SortBy.Size -> sortedBy { it.size }
            SortBy.Modified -> sortedBy { it.modified }
        }
        return if (asc) s else s.asReversed()
    }
}

@Composable
fun FolderScreen(
    path: String,
    padding: PaddingValues,
    onOpenFolder: (String) -> Unit,
    onOpenFile: (String) -> Unit,
    onShowDetail: (String) -> Unit,
    onMessage: (String) -> Unit,
    onMenu: (List<MenuItem>) -> Unit,
) {
    val vm: FolderViewModel = viewModel(key = path, factory = viewModelFactory { initializer { FolderViewModel(Repository.storage, path) } })
    val ui by vm.state.collectAsState()
    val data = ui ?: return
    val l = data.listing
    val bg = Modifier.background(MaterialTheme.colorScheme.background)

    val hp = if (data.grid) 0.dp else 20.dp
    val header: @Composable () -> Unit = {
        Column {
            Row(Modifier.padding(horizontal = hp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(l.name, style = MaterialTheme.typography.headlineMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("${l.folders.size} ${if (l.folders.size == 1) "Folder" else "Folders"} • ${l.files.size} ${if (l.files.size == 1) "File" else "Files"}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Avatars()
            }
            SortRow(data, vm, onMenu, Modifier.padding(horizontal = hp, vertical = 14.dp))
        }
    }

    AnimatedContent(data.grid, label = "layout", transitionSpec = {
        (fadeIn(Motion.fade) + scaleIn(Motion.pop, 0.92f)) togetherWith (fadeOut(Motion.fade) + scaleOut(Motion.pop, 0.92f))
    }) { grid ->
    if (grid) {
        LazyVerticalGrid(
            columns = GridCells.Fixed(3),
            contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = padding.calculateTopPadding(), bottom = padding.calculateBottomPadding()),
            horizontalArrangement = Arrangement.spacedBy(12.dp),
            verticalArrangement = Arrangement.spacedBy(14.dp),
            modifier = bg,
        ) {
            item(span = { GridItemSpan(maxLineSpan) }) { header() }
            items(l.folders, key = { it.path }) { f ->
                Column(Modifier.animateItem(placementSpec = Motion.place).springClick({ onOpenFolder(f.path) }, onLongClick = { onShowDetail(f.path) })) {
                    FolderCard("", "", papers = minOf(3, f.childCount), compact = true)
                    Text(f.name, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
                    Text(count(f), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            items(l.files, key = { it.path }) { f -> FileCard(f, Modifier.animateItem(placementSpec = Motion.place), onClick = { onOpenFile(f.path) }) }
        }
    } else {
        LazyColumn(contentPadding = padding, verticalArrangement = Arrangement.spacedBy(4.dp), modifier = bg) {
            item { header() }
            items(l.folders, key = { it.path }) { f ->
                ListRow(
                    icon = { ZIcon(R.drawable.ic_folder, tint = FolderBlue, size = 26.dp) },
                    title = f.name,
                    sub = count(f),
                    modifier = Modifier.animateItem(placementSpec = Motion.place),
                    onClick = { onOpenFolder(f.path) },
                    onLongClick = { onShowDetail(f.path) },
                )
            }
            items(l.files, key = { it.path }) { f ->
                ListRow(
                    icon = { FileTile(f) },
                    title = f.name,
                    sub = "${formatSize(f.size)} • ${f.extension.uppercase()} • ${timeAgo(f.modified)}",
                    modifier = Modifier.animateItem(placementSpec = Motion.place),
                    onClick = { onOpenFile(f.path) },
                    onLongClick = {},
                )
            }
        }
    }
    }
}

private fun count(f: FileItem) = if (f.childCount == 0) "Empty" else if (f.childCount == 1) "1 file" else "${f.childCount} files"

@Composable
private fun Avatars() {
    val colors = listOf(Color(0xFFE8892B), Color(0xFF7A3FE0), Color(0xFF1E9E5A))
    Row {
        colors.forEachIndexed { i, c ->
            Box(Modifier.offset(x = (-8 * i).dp).size(26.dp).clip(CircleShape).background(c)
                .background(Color.White.copy(alpha = 0.0f)), contentAlignment = Alignment.Center) {
                Text("ZAK"[i].toString(), color = Color.White, fontSize = 11.sp)
            }
        }
    }
}

@Composable
private fun SortRow(ui: FolderUi, vm: FolderViewModel, onMenu: (List<MenuItem>) -> Unit, modifier: Modifier) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) {
            Row(Modifier.springClick({
                onMenu(SortBy.entries.map { by -> MenuItem(by.name, by == ui.sortBy) { vm.sortBy(by) } } +
                    listOf(MenuItem("Ascending", ui.ascending) { vm.setAscending(true) }, MenuItem("Descending", !ui.ascending) { vm.setAscending(false) }))
            }).clip(RoundedCornerShape(8.dp)).padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Sort by ", style = MaterialTheme.typography.bodySmall, color = muted)
                Text(ui.sortBy.name, style = MaterialTheme.typography.labelMedium)
                ZIcon(R.drawable.ic_sort, size = 14.dp, modifier = Modifier.padding(start = 4.dp))
            }
        }
        ViewToggle(R.drawable.ic_layout_grid, ui.grid) { vm.toggleGrid(true) }
        ViewToggle(R.drawable.ic_list, !ui.grid) { vm.toggleGrid(false) }
    }
}

@Composable
private fun ViewToggle(icon: Int, active: Boolean, onClick: () -> Unit) {
    Box(Modifier.size(36.dp).springClick(onClick).clip(CircleShape), contentAlignment = Alignment.Center) {
        val tint by animateColorAsState(if (active) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f), spring(stiffness = Spring.StiffnessMediumLow), label = "tint")
        ZIcon(icon, size = 20.dp, tint = tint)
    }
}

@Composable
private fun FileCard(f: FileItem, modifier: Modifier, onClick: () -> Unit) {
    Column(modifier.springClick(onClick)) {
        Box(
            Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(14.dp)).background(extColor(f.extension).copy(alpha = 0.10f)),
            contentAlignment = Alignment.Center,
        ) { FileTile(f, size = 52.dp) }
        Text(f.name, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
        Text("${formatSize(f.size)} • ${f.extension.uppercase()}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
    }
}

@Composable
private fun ListRow(icon: @Composable () -> Unit, title: String, sub: String, modifier: Modifier, onClick: () -> Unit, onLongClick: () -> Unit) {
    Row(
        modifier.fillMaxWidth().springClick(onClick, onLongClick).padding(horizontal = 20.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(44.dp), contentAlignment = Alignment.Center) { icon() }
        Column(Modifier.padding(start = 12.dp)) {
            Text(title, style = MaterialTheme.typography.labelLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
