package app.ztorage.mobile.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.platform.LocalContext
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import app.ztorage.mobile.R
import app.ztorage.mobile.data.FolderDetail
import app.ztorage.mobile.data.Repository
import app.ztorage.mobile.ui.components.GlassButton
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.glass
import app.ztorage.mobile.ui.screens.DetailSheet
import app.ztorage.mobile.ui.screens.FolderScreen
import app.ztorage.mobile.ui.screens.HomeScreen
import app.ztorage.mobile.ui.theme.Lime
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** Holds the folder shown in the detail sheet. */
class DetailViewModel : ViewModel() {
    private val _detail = MutableStateFlow<FolderDetail?>(null)
    val detail: StateFlow<FolderDetail?> = _detail

    fun open(path: String) {
        viewModelScope.launch { _detail.value = Repository.storage.detail(path) }
    }

    fun close() { _detail.value = null }
}

@Composable
fun ZtorageApp() = StorageAccessGate { ZtorageMain() }

@Composable
private fun ZtorageMain() {
    val backdrop = rememberLayerBackdrop()
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val detailVm: DetailViewModel = viewModel()
    val detail by detailVm.detail.collectAsState()

    // Back stack of folder paths above Home (empty = Home).
    var stack by rememberSaveable { mutableStateOf(listOf<String>()) }
    var fabOpen by rememberSaveable { mutableStateOf(false) }
    var newFolderDialog by rememberSaveable { mutableStateOf(false) }
    val current = stack.lastOrNull()

    BackHandler(enabled = detail != null || fabOpen || stack.isNotEmpty()) {
        when {
            detail != null -> detailVm.close()
            fabOpen -> fabOpen = false
            else -> stack = stack.dropLast(1)
        }
    }
    val soon: (String) -> Unit = { msg -> scope.launch { snackbar.showSnackbar(msg) } }
    val ctx = LocalContext.current
    val error by Repository.storage.error.collectAsState()
    LaunchedEffect(error) { error?.let { snackbar.showSnackbar(it); Repository.storage.clearError() } }
    val openFile: (String) -> Unit = { path -> openWithApp(ctx, path)?.let(soon) }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        if (uris.isNotEmpty()) scope.launch {
            val local = withContext(Dispatchers.IO) { uris.mapNotNull { copyToCache(ctx, it) } }
            Repository.storage.upload(local, current ?: "/")
            local.forEach { java.io.File(it).delete() }
        }
    }
    val overlayOpen = fabOpen || detail != null
    val blurRadius by animateDpAsState(if (overlayOpen) 16.dp else 0.dp, label = "blur")
    val scrim by animateFloatAsState(if (overlayOpen) 0.35f else 0f, label = "scrim")
    val bars = WindowInsets.statusBars.asPaddingValues()
    val navBar = WindowInsets.navigationBars.asPaddingValues()
    val contentPadding = PaddingValues(top = bars.calculateTopPadding() + 68.dp, bottom = navBar.calculateBottomPadding() + 120.dp)

    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        // Everything glass refracts lives in this layer; glass controls are siblings drawn above it.
        Box(Modifier.fillMaxSize().then(if (blurRadius > 0.dp) Modifier.blur(blurRadius) else Modifier).layerBackdrop(backdrop)) {
            AnimatedContent(current, label = "nav") { path ->
                if (path == null) {
                    HomeScreen(contentPadding, onOpenFolder = { stack = stack + it }, onOpenFile = openFile, onShowDetail = detailVm::open, onMessage = soon)
                } else {
                    FolderScreen(path, contentPadding, onOpenFolder = { stack = stack + it }, onOpenFile = openFile, onShowDetail = detailVm::open, onMessage = soon)
                }
            }
        }

        Row(
            Modifier.fillMaxWidth().windowInsetsPadding(WindowInsets.statusBars).padding(horizontal = 20.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (current == null) {
                GlassButton(backdrop, { soon("Menu is coming soon") }) { ZIcon(R.drawable.ic_menu) }
            } else {
                GlassButton(backdrop, { stack = stack.dropLast(1) }) { ZIcon(R.drawable.ic_arrow_left) }
            }
            Box(Modifier.weight(1f))
            GlassButton(backdrop, { soon("Search is coming soon") }) { ZIcon(R.drawable.ic_search) }
            Box(Modifier.size(10.dp))
            if (current == null) {
                GlassButton(backdrop, { soon("No new notifications") }) { ZIcon(R.drawable.ic_notification) }
            } else {
                var menu by remember { mutableStateOf(false) }
                Box {
                    GlassButton(backdrop, { menu = true }) { ZIcon(R.drawable.ic_more_vertical) }
                    DropdownMenu(menu, { menu = false }) {
                        DropdownMenuItem(text = { Text("Details") }, onClick = { menu = false; detailVm.open(current) })
                    }
                }
            }
        }

        if (current == null) {
            BottomNav(backdrop, onFiles = { stack = listOf("/") }, onPeople = { soon("People is coming soon") },
                modifier = Modifier.align(Alignment.BottomStart).windowInsetsPadding(WindowInsets.navigationBars).padding(start = 20.dp, bottom = 16.dp))
        }

        if (scrim > 0f) {
            Box(
                Modifier.fillMaxSize().background(Color.Black.copy(alpha = scrim))
                    .clickable(interactionSource = remember { MutableInteractionSource() }, indication = null) {
                        fabOpen = false; detailVm.close()
                    },
            )
        }

        AnimatedVisibility(
            detail != null,
            Modifier.align(Alignment.BottomCenter),
            enter = slideInVertically { it },
            exit = slideOutVertically { it },
        ) {
            // Keep the last value while sliding out.
            val d = remember(detail) { detail }
            d?.let { DetailSheet(it, backdrop, onClose = detailVm::close) }
        }

        Column(
            Modifier.align(Alignment.BottomEnd).windowInsetsPadding(WindowInsets.navigationBars).padding(end = 20.dp, bottom = 16.dp),
            horizontalAlignment = Alignment.End,
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            AnimatedVisibility(fabOpen, enter = fadeIn() + slideInVertically { it / 2 }, exit = fadeOut() + slideOutVertically { it / 2 }) {
                Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    FabAction(backdrop, "New Document", R.drawable.ic_file_plus) { fabOpen = false; soon("New Document is coming soon") }
                    FabAction(backdrop, "Scan Document", R.drawable.ic_scan) { fabOpen = false; soon("Scanning is coming soon") }
                    FabAction(backdrop, "Upload File", R.drawable.ic_upload) { fabOpen = false; picker.launch("*/*") }
                    FabAction(backdrop, "New Folder", R.drawable.ic_folder_plus) { fabOpen = false; newFolderDialog = true }
                }
            }
            if (detail == null) {
                val turn by animateFloatAsState(if (fabOpen) 45f else 0f, label = "fab")
                GlassButton(backdrop, { fabOpen = !fabOpen }, size = 56.dp, tint = Lime, alpha = 0.9f) {
                    ZIcon(R.drawable.ic_plus, tint = Color.Black, size = 26.dp, modifier = Modifier.rotate(turn))
                }
            }
        }

        SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).windowInsetsPadding(WindowInsets.navigationBars).padding(bottom = 96.dp))
    }

    if (newFolderDialog) {
        var name by remember { mutableStateOf("") }
        val parent = current ?: "/"
        AlertDialog(
            onDismissRequest = { newFolderDialog = false },
            title = { Text("New Folder") },
            text = { OutlinedTextField(name, { name = it }, singleLine = true, placeholder = { Text("Folder name") }) },
            confirmButton = {
                TextButton(enabled = name.isNotBlank(), onClick = {
                    newFolderDialog = false
                    scope.launch { Repository.storage.createFolder(parent, name) }
                }) { Text("Create") }
            },
            dismissButton = { TextButton(onClick = { newFolderDialog = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun FabAction(backdrop: com.kyant.backdrop.Backdrop, label: String, icon: Int, onClick: () -> Unit) {
    Row(
        Modifier
            .height(44.dp)
            .glass(backdrop, CircleShape, alpha = 0.92f, tint = Color.White, lens = false)
            .clip(CircleShape)
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ZIcon(icon, size = 18.dp, tint = Color.Black)
        Text(label, color = Color.Black, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(start = 8.dp))
    }
}

@Composable
private fun BottomNav(backdrop: com.kyant.backdrop.Backdrop, onFiles: () -> Unit, onPeople: () -> Unit, modifier: Modifier) {
    val ink = MaterialTheme.colorScheme.onSurface
    Row(
        modifier.height(56.dp).glass(backdrop, CircleShape).padding(horizontal = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        NavItem(R.drawable.ic_home, active = true, ink) {}
        NavItem(R.drawable.ic_file, active = false, ink, onFiles)
        NavItem(R.drawable.ic_users, active = false, ink, onPeople)
    }
}

@Composable
private fun NavItem(icon: Int, active: Boolean, ink: Color, onClick: () -> Unit) {
    Box(
        Modifier.size(46.dp).clip(CircleShape).background(if (active) ink else Color.Transparent).clickable(onClick = onClick),
        contentAlignment = Alignment.Center,
    ) { ZIcon(icon, tint = if (active) MaterialTheme.colorScheme.surface else ink, size = 22.dp) }
}

/** Opens a file with another app through the FileProvider; returns an error message, or null. */
private fun openWithApp(ctx: android.content.Context, path: String): String? {
    val file = Repository.storage.file(path)
    val mime = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "*/*"
    val uri = androidx.core.content.FileProvider.getUriForFile(ctx, "${ctx.packageName}.files", file)
    val intent = android.content.Intent(android.content.Intent.ACTION_VIEW).setDataAndType(uri, mime)
        .addFlags(android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION or android.content.Intent.FLAG_ACTIVITY_NEW_TASK)
    return try { ctx.startActivity(intent); null } catch (e: android.content.ActivityNotFoundException) { "No app can open ${file.name}" }
}

/** Copies a picked document into the cache under its display name so the engine can upload it. */
private fun copyToCache(ctx: android.content.Context, uri: android.net.Uri): String? = runCatching {
    val name = ctx.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "file-${System.currentTimeMillis()}"
    val dir = java.io.File(ctx.cacheDir, "uploads").apply { mkdirs() }
    val out = java.io.File(dir, name)
    ctx.contentResolver.openInputStream(uri)!!.use { i -> out.outputStream().use { i.copyTo(it) } }
    out.path
}.getOrNull()
