package app.ztorage.mobile.ui.screens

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

    CompositionLocalProvider(LocalContentColor provides MaterialTheme.colorScheme.onBackground) {
        Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).padding(top = contentPadding.calculateTopPadding())) {
            // glass-looking field: translucent tinted container, hairline border, leading icon, clear button
            Row(
                Modifier.padding(horizontal = 20.dp).fillMaxWidth().clip(RoundedCornerShape(20.dp))
                    .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.6f))
                    .border(BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant), RoundedCornerShape(20.dp))
                    .padding(horizontal = 14.dp, vertical = 12.dp),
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
                if (q.isNotEmpty()) Box(Modifier.size(24.dp).springClick({ vm.query.value = "" }).clip(CircleShape), contentAlignment = Alignment.Center) {
                    ZIcon(R.drawable.ic_close, tint = muted, size = 16.dp)
                }
            }
            LazyRow(Modifier.padding(top = 12.dp), contentPadding = PaddingValues(horizontal = 20.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                items(TypeFilter.entries) { f -> Chip(f.label, f == filter) { vm.filter.value = f } }
            }
            Box(Modifier.weight(1f).fillMaxWidth()) {
                when (val s = ui) {
                    SearchUi.Idle -> Hint("Type to search")
                    SearchUi.Searching -> Hint("Searching…")
                    is SearchUi.Done -> if (s.items.isEmpty()) Hint("No results") else LazyColumn(
                        contentPadding = PaddingValues(top = 8.dp, bottom = contentPadding.calculateBottomPadding()),
                        verticalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        items(s.items, key = { it.path }) { f ->
                            val repo = vm.repo!!
                            FileRow(f, f.path.substringBeforeLast('/').ifEmpty { "/" }, Modifier.animateItem(placementSpec = Motion.place),
                                onClick = { openItem(host, repo, f) }, onLongClick = { host.showMenu(fileMenu(ctx, host, repo, f)) })
                        }
                    }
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
private fun Chip(label: String, selected: Boolean, onClick: () -> Unit) {
    val bg by animateColorAsState(if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceVariant, spring(stiffness = Spring.StiffnessMediumLow), label = "chip")
    val fg by animateColorAsState(if (selected) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurfaceVariant, spring(stiffness = Spring.StiffnessMediumLow), label = "chipText")
    Text(label, style = MaterialTheme.typography.labelMedium, color = fg, modifier = Modifier.springClick(onClick).clip(CircleShape).background(bg).padding(horizontal = 16.dp, vertical = 8.dp))
}
