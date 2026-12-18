package app.ztorage.mobile.ui.screens

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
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
import app.ztorage.mobile.data.LOCAL_ID
import app.ztorage.mobile.data.Prefs
import app.ztorage.mobile.data.Repository
import app.ztorage.mobile.data.StorageRepository
import app.ztorage.mobile.data.StorageUsage
import app.ztorage.mobile.ui.ShellActions
import app.ztorage.mobile.ui.components.FileRow
import app.ztorage.mobile.ui.components.FolderCard
import app.ztorage.mobile.ui.components.Motion
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.formatSize
import app.ztorage.mobile.ui.components.springClick
import app.ztorage.mobile.ui.components.subtitle
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn

data class HomeUi(val usage: StorageUsage, val folders: List<FileItem>, val recent: List<FileItem>)

class HomeViewModel(repo: StorageRepository) : ViewModel() {
    // Reloads when the contents change (version) or "show hidden" flips.
    val state: StateFlow<HomeUi?> = combine(repo.version, Prefs.showHidden) { _, hidden -> hidden }
        .map { hidden ->
            val shown = { i: FileItem -> hidden || !i.name.startsWith(".") }
            HomeUi(repo.usage(), repo.folders().filter(shown), repo.recent().filter(shown))
        }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), null)
}

private fun colorOf(c: Category) = when (c) {
    Category.Documents -> Color(0xFF3B1FBF)
    Category.Videos -> Color(0xFF7A2EE6)
    Category.Photos -> Color(0xFF0E9BF4)
    Category.Musics -> Color(0xFFD4F23A)
    Category.Archives -> Color(0xFFE8892B)
    else -> Color(0xFF9AA3AD)
}

private fun labelOf(c: Category) = if (c == Category.Musics) "Music" else c.name

@Composable
fun HomeScreen(contentPadding: PaddingValues, host: ShellActions) {
    val repo = Repository.storage
    val vm: HomeViewModel = viewModel(factory = viewModelFactory { initializer { HomeViewModel(repo) } })
    val ui by vm.state.collectAsState()
    val ctx = LocalContext.current
    val data = ui
    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onBackground) {
        if (data == null) {
            Box(Modifier.background(MaterialTheme.colorScheme.background).padding(contentPadding).fillMaxWidth().height(200.dp), contentAlignment = Alignment.Center) {
                Text("Loading…", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            return@CompositionLocalProvider
        }
        val seeAll = { host.openFolder(LOCAL_ID, "/") }
        LazyColumn(
            contentPadding = contentPadding,
            verticalArrangement = Arrangement.spacedBy(14.dp),
            modifier = Modifier.background(MaterialTheme.colorScheme.background),
        ) {
            item { StorageCard(data.usage) }
            if (data.folders.isNotEmpty()) {
                item { SectionHeader("Folders", seeAll) }
                item {
                    Row(Modifier.padding(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        data.folders.forEach { f ->
                            Box(Modifier.weight(1f).springClick({ host.openFolder(LOCAL_ID, f.path) }, { host.showMenu(fileMenu(ctx, host, repo, f), f.path) }).clip(RoundedCornerShape(14.dp))) {
                                FolderCard(f.name, f.subtitle(), papers = minOf(3, f.childCount))
                            }
                        }
                        repeat(2 - data.folders.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
            if (data.recent.isNotEmpty()) {
                item { SectionHeader("Recently Modified", seeAll) }
                items(data.recent, key = { it.path }) { f ->
                    FileRow(f, f.subtitle(), Modifier.animateItem(placementSpec = Motion.place), onClick = { host.openFile(LOCAL_ID, f.path) }, onLongClick = { host.showMenu(fileMenu(ctx, host, repo, f), f.path) }) {
                        Box(Modifier.size(36.dp).springClick({ host.showMenu(fileMenu(ctx, host, repo, f), f.path) }).clip(CircleShape), contentAlignment = Alignment.Center) {
                            ZIcon(R.drawable.ic_more_horizontal, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }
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
private fun StorageCard(usage: StorageUsage) {
    val line = MaterialTheme.colorScheme.outlineVariant
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Column(
        Modifier.padding(horizontal = 20.dp).fillMaxWidth().clip(RoundedCornerShape(20.dp))
            .background(MaterialTheme.colorScheme.surface).border(BorderStroke(1.dp, line), RoundedCornerShape(20.dp)).padding(16.dp),
    ) {
        Text("Storage", style = MaterialTheme.typography.labelLarge)
        Row(Modifier.padding(top = 10.dp), verticalAlignment = Alignment.Bottom) {
            Text(formatSize(usage.used), fontSize = 30.sp, fontWeight = FontWeight.SemiBold, lineHeight = 36.sp)
            if (usage.total > 0) Text(" of ${formatSize(usage.total)} used", style = MaterialTheme.typography.bodyMedium, color = muted, modifier = Modifier.padding(bottom = 4.dp))
        }
        Row(Modifier.padding(top = 12.dp).fillMaxWidth().height(10.dp).clip(CircleShape).background(line)) {
            usage.slices.filter { it.bytes > 0 }.forEach { s -> Box(Modifier.weight(s.bytes.toFloat()).height(10.dp).background(colorOf(s.category))) }
            Spacer(Modifier.weight((usage.total - usage.used).coerceAtLeast(1).toFloat()))
        }
        Column(Modifier.padding(top = 14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            usage.slices.chunked(2).forEach { row ->
                Row {
                    row.forEach { s ->
                        Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.size(10.dp).clip(CircleShape).background(colorOf(s.category)))
                            Text(labelOf(s.category), style = MaterialTheme.typography.bodySmall, color = muted, modifier = Modifier.padding(start = 8.dp).weight(1f))
                            Text(formatSize(s.bytes), style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(end = 8.dp))
                        }
                    }
                }
            }
        }
    }
}
