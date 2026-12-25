package app.ztorage.mobile.ui

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.draw.blur
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import app.ztorage.mobile.R
import app.ztorage.mobile.data.ConnectionStore
import app.ztorage.mobile.data.FolderDetail
import app.ztorage.mobile.data.LOCAL_ID
import app.ztorage.mobile.data.OpResult
import app.ztorage.mobile.data.Repository
import app.ztorage.mobile.data.TransferState
import app.ztorage.mobile.data.fileProviderUri
import app.ztorage.mobile.ui.components.GlassButton
import app.ztorage.mobile.ui.components.GlassConfirmDialog
import app.ztorage.mobile.ui.components.GlassMenu
import app.ztorage.mobile.ui.components.GlassNameDialog
import app.ztorage.mobile.ui.components.GlassToast
import app.ztorage.mobile.ui.components.MenuItem
import app.ztorage.mobile.ui.components.Motion
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.glass
import app.ztorage.mobile.ui.components.morphIn
import app.ztorage.mobile.ui.components.morphOut
import app.ztorage.mobile.ui.components.liquid.LiquidBottomTabs
import app.ztorage.mobile.ui.components.liquid.LiquidButton
import app.ztorage.mobile.ui.components.liquid.LiquidTab
import app.ztorage.mobile.ui.components.springClick
import app.ztorage.mobile.ui.components.MenuFocus
import app.ztorage.mobile.ui.screens.AddConnectionDialog
import app.ztorage.mobile.ui.screens.CloudScreen
import app.ztorage.mobile.ui.screens.DetailSheet
import app.ztorage.mobile.ui.screens.FolderScreen
import app.ztorage.mobile.ui.screens.HomeScreen
import app.ztorage.mobile.ui.screens.LinkScreen
import app.ztorage.mobile.ui.screens.TransferScreen
import app.ztorage.mobile.ui.screens.receiveDir
import app.ztorage.mobile.data.LinkEvent
import app.ztorage.mobile.data.LinkFile
import app.ztorage.mobile.data.Links
import app.ztorage.mobile.ui.components.formatSize
import app.ztorage.mobile.ui.screens.SearchScreen
import app.ztorage.mobile.ui.screens.SettingsScreen
import app.ztorage.mobile.ui.theme.Lime
import com.kyant.backdrop.Backdrop
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/** Holds the folder shown in the detail sheet. */
class DetailViewModel : ViewModel() {
    private val _detail = MutableStateFlow<FolderDetail?>(null)
    val detail: StateFlow<FolderDetail?> = _detail

    fun open(sourceId: String, path: String) {
        viewModelScope.launch { _detail.value = Repository.repo(sourceId)?.detail(path) }
    }

    fun close() { _detail.value = null }
}

@Composable
fun ZtorageApp() = StorageAccessGate { ZtorageMain() }

private class NameReq(val title: String, val hint: String, val initial: String, val confirm: String, val onDone: (String) -> Unit)
private class YesNoReq(val title: String, val message: String, val confirm: String, val destructive: Boolean, val onYes: () -> Unit, val onNo: (() -> Unit)? = null)
/** A transfer overlay: sending to [peerId], or receiving [incoming] from it. */
private class XferReq(val peerId: String, val peerName: String, val incoming: List<LinkFile>?, val preset: List<String>? = null)
private data class NavKey(val tab: Int, val entry: String?, val depth: Int)

// Stack entries are "F|sourceId|path" (folder) or "S|sourceId|path" (search under that folder).
private fun entry(kind: Char, src: String, path: String) = "$kind|$src|$path"
private val FILES_ROOT = entry('F', LOCAL_ID, "/")
private val TABS = listOf(LiquidTab(R.drawable.ic_home, "Home"), LiquidTab(R.drawable.ic_folder, "Files"), LiquidTab(R.drawable.ic_cloud, "Cloud"), LiquidTab(R.drawable.ic_settings, "Settings"))

@Composable
private fun ZtorageMain() {
    val backdrop = rememberLayerBackdrop()
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val detailVm: DetailViewModel = viewModel()
    val detail by detailVm.detail.collectAsState()
    val transfer by Repository.storage.transfer.collectAsState()
    val conns by ConnectionStore.connections.collectAsState()

    // Tabs: 0 Home, 1 Files (phone), 2 Cloud, 3 Settings. Files/Cloud keep their own back stacks of entries.
    var tab by rememberSaveable { mutableIntStateOf(0) }
    var files by rememberSaveable { mutableStateOf(listOf(FILES_ROOT)) }
    var cloud by rememberSaveable { mutableStateOf(listOf<String>()) }
    var fabOpen by rememberSaveable { mutableStateOf(false) }
    var addConn by rememberSaveable { mutableStateOf(false) }
    var toast by remember { mutableStateOf<String?>(null) }
    var menu by remember { mutableStateOf<List<MenuItem>?>(null) }
    var menuAt by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) } // where the open menu grows from; set once per open
    var touch by remember { mutableStateOf(androidx.compose.ui.geometry.Offset.Zero) } // last finger-down: menus open beside it
    LaunchedEffect(menu) { if (menu == null) MenuFocus.path = null }
    var nameReq by remember { mutableStateOf<NameReq?>(null) }
    var yesNo by remember { mutableStateOf<YesNoReq?>(null) }
    var abar by remember { mutableStateOf<ActionBar?>(null) }
    var immersive by remember { mutableStateOf(false) }
    var uploadTo by remember { mutableStateOf(LOCAL_ID to "/") }
    var linkOpen by rememberSaveable { mutableStateOf(false) }
    var xfer by remember { mutableStateOf<XferReq?>(null) }
    var pendingSend by remember { mutableStateOf<List<String>?>(null) }

    val stack = if (tab == 1) files else cloud
    val top = if (tab == 1 || tab == 2) stack.lastOrNull() else null
    val parts = top?.split("|", limit = 3)
    val inFolder = parts?.get(0) == "F"
    val topSrc = if (inFolder) parts!![1] else LOCAL_ID
    val topPath = if (inFolder) parts!![2] else "/"
    val deep = (tab == 1 && files.size > 1) || (tab == 2 && cloud.isNotEmpty())

    fun clearUi() { abar = null; immersive = false; fabOpen = false }
    fun push(kind: Char, src: String, path: String) {
        val e = entry(kind, src, path)
        clearUi()
        if (src == LOCAL_ID) { files = if (tab == 1) (if (files.last() == e) files else files + e) else listOf(FILES_ROOT, e); tab = 1 }
        else { cloud = if (cloud.lastOrNull() == e) cloud else cloud + e; tab = 2 }
    }
    fun pop(): Boolean {
        if (deep) { clearUi(); if (tab == 1) files = files.dropLast(1) else cloud = cloud.dropLast(1); return true }
        if (tab != 0) { clearUi(); tab = 0; return true }
        return false
    }
    // a removed connection must not stay on the Cloud stack
    LaunchedEffect(conns) { cloud = cloud.filter { e -> conns.any { it.id == e.split("|", limit = 3)[1] } } }

    // an incoming offer needs the user's consent before anything is written
    LaunchedEffect(Unit) { Links.repo.start() } // listen + announce from launch so peers can reach us
    LaunchedEffect(Unit) {
        Links.repo.events.collect { e ->
            if (e is LinkEvent.Offer) {
                val total = e.files.sumOf { it.size }
                yesNo = YesNoReq("Receive ${e.files.size} file${if (e.files.size == 1) "" else "s"}?", "${e.peerName} wants to send ${formatSize(total)}. Saved to Downloads/Ztorage.", "Receive", false,
                    onYes = { Links.repo.respond(e.offerId, true, receiveDir()); xfer = XferReq("", e.peerName, e.files) },
                    onNo = { Links.repo.respond(e.offerId, false, "") })
            }
        }
    }
    LaunchedEffect(Unit) { Links.repo.error.collect { it?.let { m -> toast = m; Links.repo.clearError() } } }
    LaunchedEffect(toast) { if (toast != null) { delay(2500); toast = null } }
    val say: (String) -> Unit = { toast = it }
    val host = remember {
        object : ShellActions {
            override fun toast(message: String) = say(message)
            override fun openFolder(sourceId: String, path: String) = push('F', sourceId, path)
            override fun openSearch(sourceId: String, path: String) = push('S', sourceId, path)
            override fun showDetail(sourceId: String, path: String) = detailVm.open(sourceId, path)
            override fun showMenu(items: List<MenuItem>, target: String?) { MenuFocus.path = target; menuAt = touch; menu = items }
            override fun askName(title: String, hint: String, initial: String, confirm: String, onDone: (String) -> Unit) { nameReq = NameReq(title, hint, initial, confirm, onDone) }
            override fun confirm(title: String, message: String, confirm: String, destructive: Boolean, onYes: () -> Unit) { yesNo = YesNoReq(title, message, confirm, destructive, onYes) }
            override fun setActionBar(bar: ActionBar?) { abar = bar }
            override fun setImmersive(on: Boolean) { immersive = on }
            // the app speaks virtual paths ("/Download/a.jpg"); the link engine needs the real file on disk
            override fun sendToDevice(paths: List<String>) { pendingSend = paths.map { Repository.storage.file(it).path }; linkOpen = true }
            override fun openFile(sourceId: String, path: String) {
                scope.launch {
                    val repo = Repository.repo(sourceId) ?: return@launch
                    val f = if (sourceId == LOCAL_ID) repo.file(path) else {
                        say("Downloading ${path.substringAfterLast('/')}...")
                        repo.materialize(path) ?: return@launch
                    }
                    openWithApp(ctx, f)?.let(say)
                }
            }
        }
    }

    BackHandler(enabled = true) {
        when {
            nameReq != null -> nameReq = null
            yesNo != null -> { yesNo?.onNo?.invoke(); yesNo = null }
            xfer != null -> { Links.repo.cancel(); xfer = null }
            linkOpen -> linkOpen = false
            addConn -> addConn = false
            menu != null -> menu = null
            detail != null -> detailVm.close()
            fabOpen -> fabOpen = false
            abar?.onClose != null -> abar!!.onClose!!.invoke()
            !pop() -> (ctx as? android.app.Activity)?.finish()
        }
    }

    // engine errors from the phone and from the cloud source on screen
    val errSrc = if (topSrc == LOCAL_ID) null else topSrc
    LaunchedEffect(Unit) { Repository.storage.error.collect { it?.let { m -> say(m); Repository.storage.clearError() } } }
    LaunchedEffect(errSrc) { errSrc?.let { id -> Repository.cloud(id)?.let { r -> r.error.collect { m -> m?.let { say(it); r.clearError() } } } } }

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents()) { uris ->
        if (uris.isNotEmpty()) scope.launch {
            val (src, dir) = uploadTo
            val repo = Repository.repo(src) ?: return@launch
            val local = withContext(Dispatchers.IO) { uris.mapNotNull { copyToCache(ctx, it) } }
            val r = repo.upload(local, dir)
            local.forEach { File(it).delete() }
            say(summary("Uploaded", r))
        }
    }

    val bars = WindowInsets.statusBars.asPaddingValues()
    val navBar = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()
    val overlayOpen = fabOpen || detail != null || nameReq != null || yesNo != null || addConn
    val blurRadius by animateDpAsState(if (overlayOpen) 16.dp else 0.dp, spring(stiffness = Spring.StiffnessLow), label = "blur")
    val scrim by animateFloatAsState(if (overlayOpen) 0.35f else 0f, Motion.fade, label = "scrim")
    val contentPadding = PaddingValues(top = bars.calculateTopPadding() + 68.dp, bottom = navBar + 120.dp)
    val tabsShown = !immersive
    val aboveTabs by animateDpAsState(if (tabsShown) 92.dp else 16.dp, spring(0.8f, 320f), label = "aboveTabs")
    val fabShown = !immersive && (tab == 0 || ((tab == 1 || tab == 2) && inFolder))
    val topBarShown = !immersive && (tab == 1 || tab == 2) && parts?.get(0) != "S" && (inFolder || tab == 1)
    val target = if (tab == 0) LOCAL_ID to "/" else topSrc to topPath

    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).pointerInput(Unit) {
        awaitPointerEventScope { while (true) { val e = awaitPointerEvent(androidx.compose.ui.input.pointer.PointerEventPass.Initial); e.changes.firstOrNull { it.pressed }?.let { touch = it.position } } }
    }) {
        // Everything glass refracts lives in this layer; glass controls are siblings drawn above it.
        Box(Modifier.fillMaxSize().then(if (blurRadius > 0.dp) Modifier.blur(blurRadius) else Modifier).layerBackdrop(backdrop)) {
            AnimatedContent(NavKey(tab, top, stack.size), label = "nav", transitionSpec = {
                // opening zooms in from the content, going back settles outwards; both on springs
                val fwd = targetState.tab > initialState.tab || (targetState.tab == initialState.tab && targetState.depth > initialState.depth)
                if (targetState.tab != initialState.tab) {
                    // switching tabs: the page slides the same way the glass bubble in the tab bar does
                    val dir = if (targetState.tab > initialState.tab) 1 else -1
                    (slideInHorizontally(Motion.slide) { dir * it / 3 } + fadeIn(Motion.fade)) togetherWith (slideOutHorizontally(Motion.slide) { -dir * it / 3 } + fadeOut(Motion.fade))
                } else
                (fadeIn(Motion.fade) + scaleIn(Motion.pop, if (fwd) 0.88f else 1.1f)) togetherWith (fadeOut(Motion.fade) + scaleOut(Motion.pop, if (fwd) 1.1f else 0.88f))
            }) { k ->
                val p = k.entry?.split("|", limit = 3)
                // screens without a top button row sit closer to the status bar
                val padNoBar = PaddingValues(top = bars.calculateTopPadding() + 16.dp, bottom = contentPadding.calculateBottomPadding())
                when {
                    k.tab == 0 -> HomeScreen(padNoBar, host)
                    k.tab == 3 -> SettingsScreen(padNoBar) { linkOpen = true }
                    p == null -> CloudScreen(padNoBar, host) { addConn = true }
                    p[0] == "S" -> SearchScreen(p[1], p[2], contentPadding, host)
                    else -> FolderScreen(p[1], p[2], contentPadding, host)
                }
            }
        }

        AnimatedVisibility(topBarShown, Modifier.align(Alignment.TopCenter).padding(top = bars.calculateTopPadding() + 8.dp), enter = morphIn(TransformOrigin(0.5f, 0f)), exit = morphOut(TransformOrigin(0.5f, 0f))) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically) {
                if (deep) TopButton(backdrop, R.drawable.ic_arrow_left) { pop() }
                Box(Modifier.weight(1f))
                if (inFolder) {
                    TopButton(backdrop, R.drawable.ic_search) { host.openSearch(topSrc, topPath) }
                    Box(Modifier.size(10.dp))
                    TopButton(backdrop, R.drawable.ic_more_vertical) {
                        menu = listOf(MenuItem("Details") { host.showDetail(topSrc, topPath) }, MenuItem("Refresh") { Repository.repo(topSrc)?.invalidate() })
                    }
                }
            }
        }

        AnimatedVisibility(transfer.active, Modifier.align(Alignment.TopCenter).padding(top = bars.calculateTopPadding() + 64.dp), enter = morphIn(TransformOrigin(0.5f, 0f)), exit = morphOut(TransformOrigin(0.5f, 0f))) {
            TransferPill(backdrop, transfer) { Repository.storage.cancelTransfers() }
        }

        AnimatedVisibility(tabsShown, Modifier.align(Alignment.BottomCenter).padding(bottom = navBar + 16.dp), enter = morphIn(TransformOrigin(0.5f, 1f)) + slideInVertically(Motion.slide) { it }, exit = morphOut(TransformOrigin(0.5f, 1f)) + slideOutVertically(Motion.slide) { it }) {
            LiquidBottomTabs(tab, { if (it != tab) { clearUi(); tab = it } }, backdrop, TABS, Modifier.fillMaxWidth().padding(horizontal = 20.dp))
        }

        var lastBar by remember { mutableStateOf<ActionBar?>(null) }
        abar?.let { lastBar = it }
        // while selecting, "Send" takes the + button's place (same spot, just above the action bar)
        AnimatedVisibility(abar?.topAction != null, Modifier.align(Alignment.BottomEnd).padding(end = 20.dp, bottom = navBar + 92.dp), enter = morphIn(TransformOrigin(1f, 1f)), exit = morphOut(TransformOrigin(1f, 1f))) {
            lastBar?.topAction?.let { a -> GlassButton(backdrop, a.onClick, size = 56.dp, tint = Lime, alpha = 0.9f) { ZIcon(a.icon, tint = Color.Black, size = 24.dp) } }
        }
        AnimatedVisibility(abar != null, Modifier.align(Alignment.BottomCenter).padding(bottom = navBar + aboveTabs, start = 20.dp, end = 20.dp), enter = morphIn(TransformOrigin(0.5f, 1f)), exit = morphOut(TransformOrigin(0.5f, 1f))) {
            lastBar?.let { ActionBarView(backdrop, it) }
        }

        if (scrim > 0f) {
            Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = scrim)).clickable(remember { MutableInteractionSource() }, null) { fabOpen = false; detailVm.close() })
        }

        AnimatedVisibility(
            detail != null, Modifier.align(Alignment.BottomCenter),
            enter = slideInVertically(Motion.slide) { it } + scaleIn(Motion.pop, 0.92f, TransformOrigin(0.5f, 1f)) + fadeIn(Motion.fade),
            exit = slideOutVertically(Motion.slide) { it } + scaleOut(Motion.pop, 0.92f, TransformOrigin(0.5f, 1f)) + fadeOut(Motion.fade),
        ) {
            // Keep the last value while sliding out.
            val d = remember(detail) { detail }
            d?.let { DetailSheet(it, backdrop, onClose = detailVm::close) }
        }

        AnimatedVisibility(fabShown && detail == null, Modifier.align(Alignment.BottomEnd).padding(end = 20.dp, bottom = navBar + aboveTabs), enter = morphIn(TransformOrigin(1f, 1f)), exit = morphOut(TransformOrigin(1f, 1f))) {
            Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                AnimatedVisibility(fabOpen, enter = morphIn(TransformOrigin(1f, 1f)) + slideInVertically(Motion.slide) { it / 3 }, exit = morphOut(TransformOrigin(1f, 1f))) {
                    Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        FabAction(backdrop, "New File", R.drawable.ic_file_plus) {
                            fabOpen = false
                            host.askName("New File", "File name", "", "Create") { n ->
                                scope.launch { Repository.repo(target.first)?.createFile(target.second, n)?.message()?.let(say) }
                            }
                        }
                        FabAction(backdrop, "Send to Device", R.drawable.ic_share) { fabOpen = false; linkOpen = true }
                        FabAction(backdrop, "Upload File", R.drawable.ic_upload) { fabOpen = false; uploadTo = target; picker.launch("*/*") }
                        FabAction(backdrop, "New Folder", R.drawable.ic_folder_plus) {
                            fabOpen = false
                            host.askName("New Folder", "Folder name", "", "Create") { n -> scope.launch { Repository.repo(target.first)?.createFolder(target.second, n) } }
                        }
                    }
                }
                val turn by animateFloatAsState(if (fabOpen) 45f else 0f, Motion.pop, label = "fab")
                GlassButton(backdrop, { fabOpen = !fabOpen }, size = 56.dp, tint = Lime, alpha = 0.9f) {
                    ZIcon(R.drawable.ic_plus, tint = Color.Black, size = 26.dp, modifier = Modifier.rotate(turn))
                }
            }
        }

        var lastToast by remember { mutableStateOf("") }
        toast?.let { lastToast = it }
        AnimatedVisibility(toast != null, Modifier.align(Alignment.BottomCenter).padding(bottom = navBar + aboveTabs + 8.dp + if (abar != null) 64.dp else 0.dp),
            enter = morphIn(TransformOrigin(0.5f, 1f)), exit = morphOut(TransformOrigin(0.5f, 1f))) { GlassToast(backdrop, lastToast) }

        if (linkOpen) LinkScreen(Links.repo, onSend = { p -> xfer = XferReq(p.id, p.name, null, pendingSend) }, onBack = { linkOpen = false; pendingSend = null }, onToast = say)
        xfer?.let { x -> key(x) { TransferScreen(Links.repo, x.peerId, x.peerName, x.incoming, x.preset) { Links.repo.cancel(); xfer = null; if (x.preset != null) { pendingSend = null; linkOpen = false } } } } // key: a new request must not inherit the previous (finished) screen state

        GlassMenu(backdrop, menu, menuAt, onDismiss = { menu = null })

        nameReq?.let { r ->
            GlassNameDialog(backdrop, r.title, r.hint, r.confirm, onConfirm = { nameReq = null; r.onDone(it) }, onDismiss = { nameReq = null }, initial = r.initial)
        }
        yesNo?.let { r ->
            GlassConfirmDialog(backdrop, r.title, r.message, r.confirm, r.destructive, onConfirm = { yesNo = null; r.onYes() }, onDismiss = { r.onNo?.invoke(); yesNo = null })
        }
        if (addConn) AddConnectionDialog(backdrop, onDismiss = { addConn = false }, onSaved = { addConn = false; say("Connection saved") })
    }
}

@Composable
private fun TopButton(backdrop: Backdrop, icon: Int, onClick: () -> Unit) =
    LiquidButton(onClick, backdrop, Modifier.size(44.dp)) { ZIcon(icon, tint = MaterialTheme.colorScheme.onSurface) }

@Composable
private fun FabAction(backdrop: Backdrop, label: String, icon: Int, onClick: () -> Unit) {
    Row(
        Modifier.height(44.dp).springClick(onClick).glass(backdrop, CircleShape, alpha = 0.8f, tint = MaterialTheme.colorScheme.surface, blur = 16.dp, lens = false).clip(CircleShape).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ZIcon(icon, size = 18.dp)
        Text(label, style = MaterialTheme.typography.labelMedium, modifier = Modifier.padding(start = 8.dp))
    }
}

/** Floating glass bar above the tabs: optional close, title, icon actions. */
@Composable
private fun ActionBarView(backdrop: Backdrop, bar: ActionBar) {
    Row(
        Modifier.glass(backdrop, CircleShape, alpha = 0.8f, blur = 16.dp, lens = false).padding(horizontal = 8.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        bar.onClose?.let { close ->
            Box(Modifier.size(44.dp).springClick(close).clip(CircleShape).semantics { contentDescription = "Close" }, contentAlignment = Alignment.Center) { ZIcon(R.drawable.ic_close) }
        }
        Text(bar.title, style = MaterialTheme.typography.labelLarge, maxLines = 1, modifier = Modifier.padding(horizontal = 12.dp).weight(1f, fill = false))
        bar.actions.forEach { a ->
            Box(Modifier.size(44.dp).springClick(a.onClick).clip(CircleShape).semantics { contentDescription = a.label }, contentAlignment = Alignment.Center) {
                ZIcon(a.icon, tint = if (a.destructive) Color(0xFFE5484D) else LocalContentColor.current)
            }
        }
    }
}

@Composable
private fun TransferPill(backdrop: Backdrop, t: TransferState, onCancel: () -> Unit) {
    val frac = when {
        t.bytesTotal > 0 -> t.bytesDone.toFloat() / t.bytesTotal
        t.filesTotal > 0 -> t.filesDone.toFloat() / t.filesTotal
        else -> 0f
    }.coerceIn(0f, 1f)
    val shown by animateFloatAsState(frac, spring(stiffness = Spring.StiffnessLow), label = "xfer")
    Row(
        Modifier.padding(horizontal = 20.dp).glass(backdrop, CircleShape, alpha = 0.8f, blur = 16.dp, lens = false).padding(start = 20.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.width(170.dp)) {
            Text(t.label.ifBlank { "Transferring" } + if (t.filesTotal > 0) "  ${t.filesDone}/${t.filesTotal}" else "", style = MaterialTheme.typography.labelMedium, maxLines = 1)
            Box(Modifier.padding(top = 6.dp).fillMaxWidth().height(4.dp).clip(CircleShape).background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.15f))) {
                Box(Modifier.fillMaxWidth(shown).height(4.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primary))
            }
        }
        Text("Cancel", style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(start = 8.dp).springClick(onCancel).clip(CircleShape).padding(horizontal = 14.dp, vertical = 10.dp))
    }
}

private fun summary(verb: String, r: OpResult) = buildList {
    if (r.done > 0) add("$verb ${r.done}")
    if (r.skipped.isNotEmpty()) add("${r.skipped.size} skipped (already exist)")
    if (r.failed.isNotEmpty()) add("${r.failed.size} failed: ${r.failed.first()}")
}.joinToString(", ").ifEmpty { "Nothing to do" }

/** Opens a local file with another app through the FileProvider; returns an error message, or null. */
private fun openWithApp(ctx: Context, file: File): String? {
    val mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: "*/*"
    val intent = Intent(Intent.ACTION_VIEW).setDataAndType(fileProviderUri(ctx, file), mime)
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
    return try { ctx.startActivity(intent); null } catch (e: android.content.ActivityNotFoundException) { "No app can open ${file.name}" }
}

/** Copies a picked document into the cache under its display name so the engine can upload it. */
internal fun copyToCache(ctx: Context, uri: Uri): String? = runCatching {
    val name = ctx.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
        ?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "file-${System.currentTimeMillis()}"
    val dir = File(ctx.cacheDir, "uploads").apply { mkdirs() }
    val out = File(dir, name)
    ctx.contentResolver.openInputStream(uri)!!.use { i -> out.outputStream().use { i.copyTo(it) } }
    out.path
}.getOrNull()
