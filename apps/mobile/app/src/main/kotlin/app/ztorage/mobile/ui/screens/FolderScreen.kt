package app.ztorage.mobile.ui.screens

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.height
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
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import app.ztorage.mobile.R
import app.ztorage.mobile.data.Clipboard
import app.ztorage.mobile.data.FileItem
import app.ztorage.mobile.data.FolderListing
import app.ztorage.mobile.data.Prefs
import app.ztorage.mobile.data.Repository
import app.ztorage.mobile.data.StorageRepository
import app.ztorage.mobile.ui.ActionBar
import app.ztorage.mobile.ui.BarAction
import app.ztorage.mobile.ui.ShellActions
import app.ztorage.mobile.ui.components.FileRow
import app.ztorage.mobile.ui.components.FileTile
import app.ztorage.mobile.ui.components.FolderCard
import app.ztorage.mobile.ui.components.MenuItem
import app.ztorage.mobile.ui.components.Bone
import app.ztorage.mobile.ui.components.Motion
import app.ztorage.mobile.ui.components.SkeletonGrid
import app.ztorage.mobile.ui.components.SkeletonRows
import app.ztorage.mobile.ui.components.Selectable
import app.ztorage.mobile.ui.components.FileThumb
import app.ztorage.mobile.ui.components.hasThumb
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.extColor
import app.ztorage.mobile.ui.components.formatSize
import app.ztorage.mobile.ui.components.springClick
import app.ztorage.mobile.ui.components.subtitle
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

enum class SortBy { Name, Size, Modified }

private data class Loaded(val listing: FolderListing? = null, val error: String? = null, val refreshing: Boolean = true)

data class FolderUi(val listing: FolderListing?, val error: String?, val refreshing: Boolean, val sortBy: SortBy, val ascending: Boolean)

class FolderViewModel(val repo: StorageRepository?, private val path: String) : ViewModel() {
    private val sort = MutableStateFlow(SortBy.Name to true)
    private val loaded = MutableStateFlow(Loaded())
    val selected = MutableStateFlow(emptySet<String>())

    init {
        if (repo == null) loaded.value = Loaded(error = "This connection is no longer available", refreshing = false)
        else viewModelScope.launch {
            // Reload when contents change (version, also bumped by refresh) or "show hidden" flips.
            combine(repo.version, Prefs.showHidden) { _, hidden -> hidden }.collectLatest { hidden ->
                loaded.update { it.copy(refreshing = true) }
                repo.clearError()
                val l = repo.list(path)
                val err = repo.error.value.takeIf { l.folders.isEmpty() && l.files.isEmpty() }
                val keep = { f: FileItem -> hidden || !f.name.startsWith(".") }
                val shown = l.copy(folders = l.folders.filter(keep), files = l.files.filter(keep))
                loaded.value = Loaded(shown, err, false)
                val here = (shown.folders + shown.files).map { it.path }.toSet()
                selected.update { it intersect here }
            }
        }
    }

    val state: StateFlow<FolderUi> = combine(loaded, sort) { l, (by, asc) ->
        FolderUi(l.listing?.copy(folders = l.listing.folders.sorted(by, asc), files = l.listing.files.sorted(by, asc)), l.error, l.refreshing, by, asc)
    }.stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), FolderUi(null, null, true, SortBy.Name, true))

    fun sortBy(by: SortBy) = sort.update { (_, asc) -> by to asc }
    fun setAscending(asc: Boolean) = sort.update { (by, _) -> by to asc }
    fun refresh() { repo?.invalidate() }
    fun toggle(path: String) = selected.update { if (path in it) it - path else it + path }
    fun select(paths: Collection<String>) { selected.value = paths.toSet() }
    fun clear() { selected.value = emptySet() }

    private fun List<FileItem>.sorted(by: SortBy, asc: Boolean): List<FileItem> {
        val s = when (by) {
            SortBy.Name -> sortedBy { it.name.lowercase() }
            SortBy.Size -> sortedBy { it.size }
            SortBy.Modified -> sortedBy { it.modified }
        }
        return if (asc) s else s.asReversed()
    }
}

/** Which folder screen last put up an action bar / immersive mode, so a screen that is going away does not clear its successor's. */
internal var barOwner: Any? = null

@Composable
fun FolderScreen(sourceId: String, path: String, contentPadding: PaddingValues, host: ShellActions) {
    val vm: FolderViewModel = viewModel(key = "$sourceId|$path", factory = viewModelFactory { initializer { FolderViewModel(Repository.repo(sourceId), path) } })
    val ui by vm.state.collectAsState()
    val sel by vm.selected.collectAsState()
    val grid by Prefs.gridView.collectAsState()
    val clip by Clipboard.state.collectAsState()
    val ctx = LocalContext.current
    val repo = vm.repo
    val l = ui.listing
    val all = l?.let { it.folders + it.files }.orEmpty()
    val picking = sel.isNotEmpty()

    BackHandler(picking) { vm.clear() }

    val owner = remember { Any() }
    LaunchedEffect(sel, clip, l) {
        barOwner = owner
        host.setImmersive(picking)
        host.setActionBar(when {
            repo == null -> null
            picking -> selectionBar(ctx, host, repo, all.filter { it.path in sel }, all.size, vm::clear) { vm.select(vm.state.value.listing?.let { (it.folders + it.files).map { f -> f.path } }.orEmpty()) }
            clip != null -> pasteBar(host, repo, path, clip!!.paths.size)
            else -> null
        })
    }
    DisposableEffect(Unit) {
        onDispose { if (barOwner === owner) { host.setActionBar(null); host.setImmersive(false); barOwner = null } }
    }

    fun tap(f: FileItem) { if (picking) vm.toggle(f.path) else if (repo != null) openItem(host, repo, f) }
    fun hold(f: FileItem) {
        if (picking || !f.isDir) vm.toggle(f.path)
        else if (repo != null) host.showMenu(fileMenu(ctx, host, repo, f, onSelect = { vm.toggle(f.path) }), f.path)
    }
    fun more(f: FileItem) { if (repo != null) host.showMenu(fileMenu(ctx, host, repo, f, onSelect = { vm.toggle(f.path) }), f.path) }

    val bottom = contentPadding.calculateBottomPadding() + if (picking || clip != null) 84.dp else 0.dp
    val top = contentPadding.calculateTopPadding()
    val bg = Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)

    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onBackground) {
        if (l == null) {
            if (ui.error != null) Box(bg.padding(top = top), contentAlignment = Alignment.Center) {
                Text(ui.error!!, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center, modifier = Modifier.padding(32.dp))
            } else if (repo?.source?.isLocal == true) Box(bg) // phone storage answers in ms: no skeleton, only cloud waits on a network
            else Column(bg.padding(top = top), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Bone(Modifier.padding(horizontal = 20.dp, vertical = 8.dp).width(180.dp).height(30.dp))
                if (grid) SkeletonGrid() else SkeletonRows()
            }
            return@CompositionLocalProvider
        }
        val hp = if (grid) 0.dp else 20.dp
        val header: @Composable () -> Unit = {
            Column {
                Column(Modifier.padding(horizontal = hp)) {
                    Text(l.name, style = MaterialTheme.typography.headlineMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("${l.folders.size} ${if (l.folders.size == 1) "Folder" else "Folders"} • ${l.files.size} ${if (l.files.size == 1) "File" else "Files"}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                SortRow(ui, grid, vm, { host.showMenu(it) }, Modifier.padding(horizontal = hp, vertical = 14.dp))
            }
        }
        val empty: @Composable () -> Unit = {
            if (all.isEmpty()) Column(Modifier.fillMaxWidth().padding(vertical = 48.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(ui.error ?: "Empty", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
                if (ui.error != null) Text("Retry", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(top = 12.dp).springClick(vm::refresh).clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant).padding(horizontal = 18.dp, vertical = 8.dp))
            }
        }

        AnimatedContent(grid, label = "layout", transitionSpec = {
            (fadeIn(Motion.fade) + scaleIn(Motion.pop, 0.92f)) togetherWith (fadeOut(Motion.fade) + scaleOut(Motion.pop, 0.92f))
        }) { asGrid ->
            if (asGrid) {
                LazyVerticalGrid(
                    columns = GridCells.Fixed(3),
                    contentPadding = PaddingValues(start = 20.dp, end = 20.dp, top = top, bottom = bottom),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                    modifier = bg,
                ) {
                    item(span = { GridItemSpan(maxLineSpan) }) { header() }
                    item(span = { GridItemSpan(maxLineSpan) }) { empty() }
                    items(l.folders, key = { it.path }) { f ->
                        Selectable(f.path in sel, Modifier.animateItem(placementSpec = Motion.place), { tap(f) }, { hold(f) }, path = f.path) {
                            Column(Modifier.padding(4.dp)) {
                                FolderCard("", "", papers = minOf(3, f.childCount), compact = true)
                                Text(f.name, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
                                Text(f.subtitle(), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                            }
                        }
                    }
                    items(l.files, key = { it.path }) { f ->
                        Selectable(f.path in sel, Modifier.animateItem(placementSpec = Motion.place), { tap(f) }, { hold(f) }, path = f.path) {
                            Column(Modifier.padding(4.dp)) {
                                Box(Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(14.dp)).background(extColor(f.extension).copy(alpha = 0.10f)), contentAlignment = Alignment.Center) {
                                    val th = repo?.takeIf { it.source.isLocal }?.file(f.path)
                                    if (th != null && hasThumb(f.extension)) FileThumb(th, f.extension, 360, Modifier.fillMaxSize()) { FileTile(f, size = 52.dp) } else FileTile(f, size = 52.dp)
                                }
                                Text(f.name, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.padding(top = 6.dp))
                                Text("${formatSize(f.size)} • ${f.extension.uppercase()}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
                            }
                        }
                    }
                }
            } else {
                LazyColumn(contentPadding = PaddingValues(top = top, bottom = bottom), verticalArrangement = Arrangement.spacedBy(2.dp), modifier = bg) {
                    item { header() }
                    item { empty() }
                    items(all, key = { it.path }) { f ->
                        FileRow(f, f.subtitle(), Modifier.animateItem(placementSpec = Motion.place), f.path in sel, { tap(f) }, { hold(f) }, thumb = repo?.takeIf { it.source.isLocal }?.file(f.path), trailing = {
                            if (!picking) Box(Modifier.size(36.dp).springClick({ more(f) }).clip(CircleShape), contentAlignment = Alignment.Center) {
                                ZIcon(R.drawable.ic_more_horizontal, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        })
                    }
                }
            }
        }
    }
}

internal fun selectionBar(ctx: android.content.Context, host: ShellActions, repo: StorageRepository, items: List<FileItem>, total: Int, clear: () -> Unit, selectAll: () -> Unit): ActionBar {
    val paths = items.map { it.path }
    val local = repo.source.isLocal
    return ActionBar("${items.size} selected", buildList {
        if (!local) add(BarAction(R.drawable.ic_download, "Download") { download(host, repo, paths); clear() })
        add(BarAction(R.drawable.ic_copy, "Copy") { Clipboard.copy(repo.source, paths); clear(); host.toast("${paths.size} copied") })
        add(BarAction(R.drawable.ic_scissors, "Cut") { Clipboard.cut(repo.source, paths); clear(); host.toast("${paths.size} cut") })
        if (items.size == 1) add(BarAction(R.drawable.ic_edit, "Rename") { rename(host, repo, items[0]); clear() })
        if (items.size < total) add(BarAction(R.drawable.ic_select_all, "Select all") { selectAll() })
        add(BarAction(R.drawable.ic_trash, "Delete", destructive = true) { delete(host, repo, paths) { clear() } })
    }, onClose = clear, topAction = if (!local) null else BarAction(R.drawable.ic_share, "Send") {
        host.showMenu(buildList {
            add(MenuItem("Send with Ztorage") { host.sendToDevice(paths); clear() })
            if (items.none { it.isDir }) add(MenuItem("Share…") { share(ctx, host, repo, paths) { clear() } })
        })
    })
}

private fun pasteBar(host: ShellActions, repo: StorageRepository, dir: String, n: Int) =
    ActionBar("$n ${if (n == 1) "item" else "items"} to paste", listOf(
        BarAction(R.drawable.ic_paste, "Paste here") { paste(host, repo, dir) },
        BarAction(R.drawable.ic_close, "Cancel") { Clipboard.clear() },
    ))

@Composable
private fun SortRow(ui: FolderUi, grid: Boolean, vm: FolderViewModel, onMenu: (List<MenuItem>) -> Unit, modifier: Modifier) {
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
        val spin = if (ui.refreshing) rememberInfiniteTransition(label = "spin").animateFloat(0f, 360f, infiniteRepeatable(tween(900, easing = LinearEasing), RepeatMode.Restart), label = "deg").value else 0f
        Box(Modifier.size(36.dp).springClick(vm::refresh).clip(CircleShape), contentAlignment = Alignment.Center) {
            ZIcon(R.drawable.ic_refresh, size = 20.dp, tint = muted, modifier = Modifier.graphicsLayer { rotationZ = spin })
        }
        ViewToggle(R.drawable.ic_layout_grid, grid) { Prefs.setGridView(true) }
        ViewToggle(R.drawable.ic_list, !grid) { Prefs.setGridView(false) }
    }
}

@Composable
private fun ViewToggle(icon: Int, active: Boolean, onClick: () -> Unit) {
    Box(Modifier.size(36.dp).springClick(onClick).clip(CircleShape), contentAlignment = Alignment.Center) {
        val tint by animateColorAsState(if (active) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.6f), spring(stiffness = Spring.StiffnessMediumLow), label = "tint")
        ZIcon(icon, size = 20.dp, tint = tint)
    }
}
