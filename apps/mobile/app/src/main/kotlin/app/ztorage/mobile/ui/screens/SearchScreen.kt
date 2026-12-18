package app.ztorage.mobile.ui.screens

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import app.ztorage.mobile.ui.components.glass
import com.kyant.backdrop.Backdrop
import com.kyant.backdrop.backdrops.layerBackdrop
import com.kyant.backdrop.backdrops.rememberLayerBackdrop
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.spring
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.lifecycle.viewmodel.initializer
import androidx.lifecycle.viewmodel.viewModelFactory
import androidx.compose.runtime.remember
import app.ztorage.mobile.R
import app.ztorage.mobile.data.FileItem
import app.ztorage.mobile.data.Repository
import app.ztorage.mobile.data.StorageRepository
import app.ztorage.mobile.ui.ShellActions
import app.ztorage.mobile.ui.components.FileRow
import app.ztorage.mobile.ui.components.Motion
import app.ztorage.mobile.ui.components.SkeletonRows
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.springClick
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.transformLatest

enum class TypeFilter(val label: String, val ext: List<String>) {
    All("All", emptyList()),
    Documents("Documents", listOf("doc", "docx", "xls", "xlsx", "ppt", "pptx", "pdf", "txt", "csv", "odt", "md", "rtf")),
    Images("Images", listOf("png", "jpg", "jpeg", "gif", "webp", "heic", "bmp")),
    Videos("Videos", listOf("mp4", "mov", "mkv", "avi", "webm", "3gp")),
    Audio("Audio", listOf("mp3", "wav", "flac", "m4a", "ogg", "aac")),
    Archives("Archives", listOf("zip", "rar", "7z", "tar", "gz")),
}

sealed interface SearchUi {
    data object Idle : SearchUi
    data object Searching : SearchUi
    data class Done(val items: List<FileItem>) : SearchUi
}

@OptIn(FlowPreview::class, ExperimentalCoroutinesApi::class)
class SearchViewModel(val repo: StorageRepository?, path: String) : ViewModel() {
    val query = MutableStateFlow("")
    val filter = MutableStateFlow(TypeFilter.All)

    val state: StateFlow<SearchUi> = combine(query.debounce(350).map { it.trim() }.distinctUntilChanged(), filter) { q, f -> q to f }
        .transformLatest { (q, f) ->
            if (repo == null || (q.isEmpty() && f == TypeFilter.All)) emit(SearchUi.Idle)
            else { emit(SearchUi.Searching); emit(SearchUi.Done(repo.search(path, q, f.ext))) }
        }
        .stateIn(viewModelScope, SharingStarted.WhileSubscribed(5_000), SearchUi.Idle)
}

@Composable
fun SearchScreen(sourceId: String, path: String, contentPadding: PaddingValues, host: ShellActions) {
    val vm: SearchViewModel = viewModel(key = "$sourceId|$path", factory = viewModelFactory { initializer { SearchViewModel(Repository.repo(sourceId), path) } })
    val q by vm.query.collectAsState()
    val filter by vm.filter.collectAsState()
    val ui by vm.state.collectAsState()
    val ctx = LocalContext.current
    val focus = remember { FocusRequester() }
    val muted = MaterialTheme.colorScheme.onSurfaceVariant

    DisposableEffect(Unit) { host.setImmersive(true); onDispose { host.setImmersive(false) } }
    LaunchedEffect(Unit) { focus.requestFocus() }

    val backdrop = rememberLayerBackdrop()
    var shown by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { shown = true }
    val pop by animateFloatAsState(if (shown) 1f else 0.85f, Motion.pop, label = "searchPop")
    val barTop = contentPadding.calculateTopPadding()

    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onBackground) {
        Box(Modifier.fillMaxSize()) {
            // results scroll underneath the glass field and chips, so the glass has real content to refract
            Box(Modifier.fillMaxSize().layerBackdrop(backdrop).background(MaterialTheme.colorScheme.background)) {
                AnimatedContent(ui, Modifier.fillMaxSize(), label = "results", transitionSpec = {
                    (fadeIn(Motion.fade) + scaleIn(Motion.pop, initialScale = 0.94f)) togetherWith fadeOut(Motion.fade)
                }) { s ->
                    when (s) {
                        SearchUi.Idle -> Hint("Type to search")
                        SearchUi.Searching -> SkeletonRows(7, Modifier.padding(top = barTop + 124.dp))
                        is SearchUi.Done -> if (s.items.isEmpty()) Hint("No results") else LazyColumn(
                            contentPadding = PaddingValues(top = barTop + 124.dp, bottom = contentPadding.calculateBottomPadding()),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            items(s.items, key = { it.path }) { f ->
                                val repo = vm.repo!!
                                FileRow(f, f.path.substringBeforeLast('/').ifEmpty { "/" }, Modifier.animateItem(fadeInSpec = Motion.fade, placementSpec = Motion.place),
                                    onClick = { openItem(host, repo, f) }, onLongClick = { host.showMenu(fileMenu(ctx, host, repo, f), f.path) })
                            }
                        }
                    }
                }
            }
            Column(Modifier.padding(top = barTop).graphicsLayer { scaleX = pop; scaleY = pop; alpha = (pop - 0.85f) / 0.15f; transformOrigin = TransformOrigin(0.5f, 0f) }) {
                val shape = RoundedCornerShape(24.dp)
                Row(
                    Modifier.padding(horizontal = 20.dp).fillMaxWidth().glass(backdrop, shape, alpha = 0.6f, blur = 14.dp, lens = false)
                        .border(BorderStroke(1.dp, Color.White.copy(alpha = 0.18f)), shape).padding(horizontal = 16.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    ZIcon(R.drawable.ic_search, tint = muted, size = 20.dp)
                    Box(Modifier.weight(1f).padding(horizontal = 10.dp)) {
                        if (q.isEmpty()) Text("Search files", style = MaterialTheme.typography.bodyLarge, color = muted)
                        BasicTextField(
                            q, { vm.query.value = it }, Modifier.fillMaxWidth().focusRequester(focus),
                            singleLine = true,
                            textStyle = MaterialTheme.typography.bodyLarge.copy(color = MaterialTheme.colorScheme.onSurface),
                            cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
                        )
                    }
                    AnimatedVisibility(q.isNotEmpty(), enter = scaleIn(Motion.pop) + fadeIn(Motion.fade), exit = scaleOut(Motion.pop) + fadeOut(Motion.fade)) {
                        Box(Modifier.size(28.dp).springClick({ vm.query.value = "" }).clip(CircleShape), contentAlignment = Alignment.Center) {
                            ZIcon(R.drawable.ic_close, tint = muted, size = 16.dp)
                        }
                    }
                }
                LazyRow(Modifier.padding(top = 12.dp), contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    items(TypeFilter.entries) { f -> Chip(backdrop, f.label, f == filter) { vm.filter.value = f } }
                }
            }
        }
    }
}

@Composable
private fun Hint(text: String) =
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Text(text, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
    }

@Composable
private fun Chip(backdrop: Backdrop, label: String, selected: Boolean, onClick: () -> Unit) {
    val cs = MaterialTheme.colorScheme
    val tint by animateColorAsState(if (selected) cs.primary else cs.surface, spring(stiffness = Spring.StiffnessMediumLow), label = "chip")
    val fg by animateColorAsState(if (selected) cs.onPrimary else cs.onSurface, spring(stiffness = Spring.StiffnessMediumLow), label = "chipText")
    val grow by animateFloatAsState(if (selected) 1.06f else 1f, Motion.pop, label = "chipGrow")
    Text(label, style = MaterialTheme.typography.labelMedium, color = fg,
        modifier = Modifier.springClick(onClick).graphicsLayer { scaleX = grow; scaleY = grow }
            .glass(backdrop, CircleShape, tint, alpha = if (selected) 0.9f else 0.55f, blur = 12.dp, lens = false)
            .clip(CircleShape).padding(horizontal = 16.dp, vertical = 8.dp))
}
