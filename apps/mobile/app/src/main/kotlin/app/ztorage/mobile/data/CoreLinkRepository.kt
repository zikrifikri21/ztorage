package app.ztorage.mobile.data

import android.content.Context
import android.os.Build
import app.ztorage.mobile.ui.screens.receiveDir
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.ztorage_ffi.FfiLinkEvent
import uniffi.ztorage_ffi.FfiLinkNode
import uniffi.ztorage_ffi.LinkListener

/** [LinkRepository] backed by the Rust engine (`ztorage-link`) through UniFFI. Local network only. */
class CoreLinkRepository(private val ctx: Context, private val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)) : LinkRepository {
    private val _peers = MutableStateFlow<List<LinkPeer>>(emptyList())
    private val _invite = MutableStateFlow<String?>(null)
    private val _events = MutableSharedFlow<LinkEvent>(extraBufferCapacity = 256)
    private val _error = MutableStateFlow<String?>(null)
    private var node: FfiLinkNode? = null
    private var handle: ULong? = null
    private var poll: Job? = null

    override val peers: StateFlow<List<LinkPeer>> = _peers
    override val inviteUri: StateFlow<String?> = _invite
    override val events: SharedFlow<LinkEvent> = _events
    override val error: StateFlow<String?> = _error
    override fun clearError() { _error.value = null }

    private val listener = object : LinkListener {
        override fun onEvent(e: FfiLinkEvent) {
            when (e) {
                is FfiLinkEvent.Offered -> _events.tryEmit(LinkEvent.Offer(e.id.toString(), e.from, e.files.map { LinkFile(it.relPath, it.size.toLong()) }))
                is FfiLinkEvent.Progress -> _events.tryEmit(LinkEvent.Progress(e.done.toLong(), e.total.toLong(), e.file, e.speedBps.toLong()))
                is FfiLinkEvent.Finished -> _events.tryEmit(LinkEvent.Finished)
                is FfiLinkEvent.Failed -> _events.tryEmit(LinkEvent.Failed(e.message))
                is FfiLinkEvent.Cancelled -> _events.tryEmit(LinkEvent.Failed("Cancelled"))
                else -> Unit
            }
        }
    }

    override suspend fun start() {
        withContext(Dispatchers.IO) {
            if (node != null) return@withContext
            runCatching {
                val dir = File(ctx.filesDir, "link").apply { mkdirs() }.path
                node = FfiLinkNode.start(dir, Build.MODEL ?: "Android", receiveDir(), listener)
            }.onFailure { _error.value = "Device transfer unavailable: ${it.message}"; return@withContext }
            refresh(newInvite = true)
        }
        poll?.cancel()
        poll = scope.launch {
            var ticks = 0
            while (isActive) {
                delay(2_000)
                ticks++
                refresh(newInvite = ticks % 240 == 0) // invites last 10 min; renew every 8
            }
        }
    }

    private fun refresh(newInvite: Boolean) {
        val n = node ?: return
        runCatching {
            val online = n.online().map { it.peer.fingerprint }.toSet()
            _peers.value = n.peers().map { LinkPeer(it.fingerprint, it.name, it.fingerprint in online) }
            if (newInvite || _invite.value == null) _invite.value = n.inviteUri()
        }
    }

    override fun stop() { poll?.cancel(); poll = null }

    override suspend fun pair(uri: String): String? = withContext(Dispatchers.IO) {
        val n = node ?: return@withContext "Device transfer isn't running"
        runCatching { n.pair(uri) }.fold({ refresh(false); null }, { it.message ?: "Pairing failed" })
    }

    override fun send(peerId: String, paths: List<String>) {
        val n = node ?: return
        scope.launch { handle = runCatching { n.send(peerId, paths) }.getOrNull() }
    }

    override fun respond(offerId: String, accept: Boolean, destDir: String) {
        val n = node ?: return
        scope.launch {
            if (accept && destDir.isNotEmpty()) runCatching { n.setDownloadDir(destDir) }
            offerId.toULongOrNull()?.let { n.respond(it, accept) }
        }
    }

    override fun cancel() { val n = node ?: return; handle?.let { h -> scope.launch { runCatching { n.cancel(h) } } } }
}
