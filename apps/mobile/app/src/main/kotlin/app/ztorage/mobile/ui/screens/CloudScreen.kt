package app.ztorage.mobile.ui.screens

import androidx.compose.foundation.background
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import app.ztorage.mobile.R
import app.ztorage.mobile.data.Connection
import app.ztorage.mobile.data.ConnectionKind
import app.ztorage.mobile.data.ConnectionStore
import app.ztorage.mobile.data.Credentials
import app.ztorage.mobile.ui.ShellActions
import app.ztorage.mobile.ui.components.DialogButtons
import app.ztorage.mobile.ui.components.GlassDialogFrame
import app.ztorage.mobile.ui.components.GlassField
import app.ztorage.mobile.ui.components.Segmented
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.springClick
import app.ztorage.mobile.ui.theme.Lime
import com.kyant.backdrop.Backdrop
import kotlinx.coroutines.launch

/** Cloud tab root: the saved connections. Tapping one opens its bucket root as a FolderScreen. */
@Composable
fun CloudScreen(contentPadding: PaddingValues, host: ShellActions, onAdd: () -> Unit) {
    val conns by ConnectionStore.connections.collectAsState()
    val ink = MaterialTheme.colorScheme.onSurface
    if (conns.isEmpty()) {
        Column(Modifier.fillMaxSize().padding(contentPadding).padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.Center) {
            ZIcon(R.drawable.ic_cloud, size = 56.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Text("No cloud connections", style = MaterialTheme.typography.titleLarge, modifier = Modifier.padding(top = 16.dp))
            Text("Connect an S3, DigitalOcean Spaces or other S3-compatible bucket to browse and move files.", textAlign = TextAlign.Center,
                color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.padding(top = 8.dp))
            AddPill(onAdd, Modifier.padding(top = 24.dp))
        }
        return
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = contentPadding, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        item { Text("Cloud", style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) }
        items(conns, key = { it.id }) { c ->
            val remove = { host.confirm("Remove connection", "Remove \"${c.name}\" from this phone? Files in the bucket are not touched.", "Remove", true) { ConnectionStore.remove(c.id) } }
            Row(
                Modifier.padding(horizontal = 20.dp).fillMaxWidth().springClick({ host.openFolder(c.id, "/") }, remove, pressedScale = 0.97f)
                    .clip(RoundedCornerShape(24.dp)).background(ink.copy(alpha = 0.06f)).padding(16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Box(Modifier.size(48.dp).clip(CircleShape).background(Lime), contentAlignment = Alignment.Center) { ZIcon(R.drawable.ic_cloud, tint = Color.Black) }
                Column(Modifier.weight(1f).padding(horizontal = 14.dp)) {
                    Text(c.name, style = MaterialTheme.typography.titleMedium, maxLines = 1)
                    Text(listOf(kindLabel(c.kind), c.bucket, c.region).filter { it.isNotBlank() }.joinToString(" · "), maxLines = 1,
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Box(Modifier.size(40.dp).springClick(remove).clip(CircleShape), contentAlignment = Alignment.Center) {
                    ZIcon(R.drawable.ic_trash, size = 20.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
        item { AddPill(onAdd, Modifier.padding(horizontal = 20.dp, vertical = 4.dp)) }
    }
}

private fun kindLabel(k: ConnectionKind) = when (k) { ConnectionKind.S3 -> "Amazon S3"; ConnectionKind.DigitalOcean -> "DigitalOcean"; ConnectionKind.CustomS3 -> "S3 compatible" }

@Composable
private fun AddPill(onClick: () -> Unit, modifier: Modifier = Modifier) =
    Row(modifier.springClick(onClick).clip(CircleShape).background(Lime).padding(horizontal = 22.dp, vertical = 13.dp), verticalAlignment = Alignment.CenterVertically) {
        ZIcon(R.drawable.ic_plus, tint = Color.Black, size = 18.dp)
        Text("Add connection", color = Color.Black, style = MaterialTheme.typography.labelLarge, modifier = Modifier.padding(start = 8.dp))
    }

/** Add-connection dialog. Drawn by the shell above everything; ConnectionStore.add tests the keys before saving. */
@Composable
fun AddConnectionDialog(backdrop: Backdrop, onDismiss: () -> Unit, onSaved: () -> Unit) {
    val scope = rememberCoroutineScope()
    var kind by remember { mutableStateOf(ConnectionKind.S3) }
    var name by remember { mutableStateOf("") }
    var endpoint by remember { mutableStateOf("") }
    var region by remember { mutableStateOf("") }
    var bucket by remember { mutableStateOf("") }
    var access by remember { mutableStateOf("") }
    var secret by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }
    val focus = remember { FocusRequester() }
    val save = {
        if (!busy) {
            busy = true; error = null
            scope.launch {
                val conn = Connection(name.trim(), kind, if (kind == ConnectionKind.CustomS3) endpoint else "", region, bucket)
                error = ConnectionStore.add(conn, Credentials(access, secret))
                busy = false
                if (error == null) onSaved()
            }
        }
    }
    GlassDialogFrame(backdrop, { if (!busy) onDismiss() }) {
        Text("Add connection", style = MaterialTheme.typography.titleLarge)
        Segmented(listOf(ConnectionKind.S3 to "S3", ConnectionKind.DigitalOcean to "Spaces", ConnectionKind.CustomS3 to "Custom"), kind, { kind = it }, Modifier.padding(top = 16.dp))
        val gap = Modifier.padding(top = 10.dp)
        GlassField(name, { name = it }, "Name", Modifier.padding(top = 14.dp), focus = focus, last = false)
        if (kind == ConnectionKind.CustomS3) GlassField(endpoint, { endpoint = it }, "Endpoint (https://...)", gap, last = false)
        GlassField(region, { region = it }, if (kind == ConnectionKind.DigitalOcean) "Region (e.g. nyc3)" else "Region (e.g. us-east-1)", gap, last = false)
        GlassField(bucket, { bucket = it }, "Bucket", gap, last = false)
        GlassField(access, { access = it }, "Access key", gap, last = false)
        GlassField(secret, { secret = it }, "Secret key", gap, password = true, onDone = save)
        error?.let { Text(it, color = Color(0xFFE5484D), style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(top = 12.dp)) }
        DialogButtons(if (busy) "Connecting..." else "Test & save", save, { if (!busy) onDismiss() }, enabled = !busy, modifier = Modifier.padding(top = 18.dp))
    }
}
