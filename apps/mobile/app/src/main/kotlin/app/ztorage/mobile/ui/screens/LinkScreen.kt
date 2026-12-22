package app.ztorage.mobile.ui.screens

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import app.ztorage.mobile.LinkService
import app.ztorage.mobile.R
import app.ztorage.mobile.data.LinkPeer
import app.ztorage.mobile.data.LinkRepository
import app.ztorage.mobile.data.Prefs
import app.ztorage.mobile.ui.components.Segmented
import app.ztorage.mobile.ui.components.ZIcon
import app.ztorage.mobile.ui.components.springClick
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import com.google.zxing.BarcodeFormat
import com.google.zxing.qrcode.QRCodeWriter
import kotlinx.coroutines.launch

/** Black-on-white QR (always high contrast so any scanner reads it, in dark theme too). */
private fun qr(text: String, px: Int = 512): Bitmap {
    val m = QRCodeWriter().encode(text, BarcodeFormat.QR_CODE, px, px)
    val pix = IntArray(px * px) { if (m[it % px, it / px]) 0xFF000000.toInt() else 0xFFFFFFFF.toInt() }
    return Bitmap.createBitmap(pix, px, px, Bitmap.Config.ARGB_8888)
}

/** Paired devices, our own invite (QR + text), and pairing by scan or paste. Local network only. */
@Composable
fun LinkScreen(link: LinkRepository, onSend: (LinkPeer) -> Unit, onBack: () -> Unit, onToast: (String) -> Unit) {
    val ctx = LocalContext.current
    val scope = rememberCoroutineScope()
    val peers by link.peers.collectAsState()
    val invite by link.inviteUri.collectAsState()
    val background by Prefs.linkBackground.collectAsState()
    var pasted by remember { mutableStateOf("") }
    LaunchedEffect(Unit) { link.start() }

    fun pair(uri: String) = scope.launch { onToast(link.pair(uri.trim()) ?: "Paired") }
    fun scan() {
        val opts = GmsBarcodeScannerOptions.Builder().setBarcodeFormats(com.google.mlkit.vision.barcode.common.Barcode.FORMAT_QR_CODE).build()
        GmsBarcodeScanning.getClient(ctx, opts).startScan()
            .addOnSuccessListener { it.rawValue?.let(::pair) }
            .addOnFailureListener { onToast("Scanner unavailable. Paste the invite instead.") }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).statusBarsPadding().navigationBarsPadding()) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(44.dp).springClick(onBack).clip(CircleShape), contentAlignment = Alignment.Center) { ZIcon(R.drawable.ic_arrow_left) }
            Text("Send to device", style = MaterialTheme.typography.headlineMedium, modifier = Modifier.padding(start = 8.dp))
        }
        Column(Modifier.weight(1f).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Panel {
                Text("Paired devices", style = MaterialTheme.typography.titleMedium)
                if (peers.isEmpty()) Muted("None yet. Scan the other device's invite below.", Modifier.padding(top = 6.dp))
                peers.forEach { p ->
                    Row(Modifier.fillMaxWidth().padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                        Box(Modifier.size(10.dp).clip(CircleShape).background(if (p.online) Color(0xFF1E9E5A) else MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f)))
                        Column(Modifier.weight(1f).padding(start = 12.dp)) {
                            Text(p.name, style = MaterialTheme.typography.labelLarge, maxLines = 1)
                            Muted(if (p.online) "Online" else "Offline")
                        }
                        Text(
                            "Send", color = if (p.online) MaterialTheme.colorScheme.background else MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.labelLarge,
                            modifier = Modifier.springClick({ onSend(p) }, enabled = p.online).clip(CircleShape)
                                .background(if (p.online) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface.copy(alpha = 0.08f))
                                .padding(horizontal = 18.dp, vertical = 9.dp),
                        )
                    }
                }
            }
            Panel {
                Text("Add a device", style = MaterialTheme.typography.titleMedium)
                Muted("Scan the invite shown on the other device, or paste it.", Modifier.padding(top = 6.dp))
                Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    Pill("Scan QR", ::scan)
                }
                BasicTextField(
                    pasted, { pasted = it }, singleLine = true,
                    textStyle = MaterialTheme.typography.bodyMedium.copy(color = MaterialTheme.colorScheme.onSurface),
                    cursorBrush = SolidColor(MaterialTheme.colorScheme.primary),
                    modifier = Modifier.padding(top = 12.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.06f)).padding(14.dp),
                    decorationBox = { inner -> if (pasted.isEmpty()) Muted("ztorage://pair?…"); inner() },
                )
                if (pasted.isNotBlank()) Pill("Pair", { pair(pasted); pasted = "" }, Modifier.padding(top = 10.dp))
            }
            Panel {
                Text("This device", style = MaterialTheme.typography.titleMedium)
                val uri = invite
                if (uri == null) Muted("Starting…", Modifier.padding(top = 6.dp)) else {
                    Image(
                        remember(uri) { qr(uri).asImageBitmap() }, "Invite QR code",
                        Modifier.padding(top = 12.dp).size(200.dp).clip(RoundedCornerShape(16.dp)).align(Alignment.CenterHorizontally),
                    )
                    Row(Modifier.padding(top = 12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Pill("Copy", { (ctx.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("invite", uri)); onToast("Invite copied") })
                        Pill("Share", { ctx.startActivity(Intent.createChooser(Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, uri), null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) })
                    }
                }
            }
            Panel {
                Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Column {
                        Text("Keep receiving in background", style = MaterialTheme.typography.titleMedium)
                        Muted("Shows a notification while this device waits for files.")
                    }
                    Segmented(listOf(true to "On", false to "Off"), background, { Prefs.setLinkBackground(it); LinkService.set(ctx, it) })
                }
            }
        }
    }
}

@Composable
private fun Panel(content: @Composable androidx.compose.foundation.layout.ColumnScope.() -> Unit) =
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(24.dp)).background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.06f)).padding(18.dp), content = content)

@Composable
private fun Muted(text: String, modifier: Modifier = Modifier) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = modifier)

@Composable
private fun Pill(text: String, onClick: () -> Unit, modifier: Modifier = Modifier) =
    Text(
        text, style = MaterialTheme.typography.labelLarge,
        modifier = modifier.springClick(onClick).clip(CircleShape).background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.1f)).padding(horizontal = 18.dp, vertical = 9.dp),
    )
