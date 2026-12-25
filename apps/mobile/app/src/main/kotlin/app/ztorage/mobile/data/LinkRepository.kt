package app.ztorage.mobile.data

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch

/** Device-to-device transfer ("Ztorage Link"). Local network only: nothing here touches cloud sources. */
data class LinkPeer(val id: String, val name: String, val online: Boolean)
data class LinkFile(val name: String, val size: Long, val isDir: Boolean = false)

sealed interface LinkEvent {
    /** A paired peer wants to send [files]; answer with [LinkRepository.respond]. */
    data class Offer(val offerId: String, val peerName: String, val files: List<LinkFile>) : LinkEvent
    data class Progress(val done: Long, val total: Long, val file: String, val speedBps: Long) : LinkEvent
    data object Finished : LinkEvent
    /** The link dropped; the transfer resumes by itself, this is not a failure. */
    data class Reconnecting(val attempt: Int) : LinkEvent
    data class Failed(val message: String) : LinkEvent
}

/** Every method reports problems through [error] / return values, never by throwing (same contract as [StorageRepository]). */
interface LinkRepository {
    val peers: StateFlow<List<LinkPeer>>
    /** Our own `ztorage://` invite (shown as text / QR), null until [start] has run. */
    val inviteUri: StateFlow<String?>
    val events: SharedFlow<LinkEvent>
    val error: StateFlow<String?>
    fun clearError()

    /** Starts listening + discovery. Safe to call twice. */
    suspend fun start()
    fun stop()
    /** Pairs with the peer behind a scanned/pasted invite. Returns an error message, or null on success. */
    suspend fun pair(uri: String): String?
    fun send(peerId: String, paths: List<String>)
    fun respond(offerId: String, accept: Boolean, destDir: String)
    fun cancel()
}

/** In-memory stand-in so the UI runs and unit-tests without the native library (like [FakeStorageRepository]). */
class FakeLinkRepository(private val scope: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)) : LinkRepository {
    private val _peers = MutableStateFlow(listOf(LinkPeer("p1", "Pixel 8", true), LinkPeer("p2", "Office laptop", true), LinkPeer("p3", "Old tablet", false)))
    private val _invite = MutableStateFlow<String?>(null)
    private val _events = MutableSharedFlow<LinkEvent>(extraBufferCapacity = 64)
    private val _error = MutableStateFlow<String?>(null)
    private var job: Job? = null

    override val peers: StateFlow<List<LinkPeer>> = _peers
    override val inviteUri: StateFlow<String?> = _invite
    override val events: SharedFlow<LinkEvent> = _events
    override val error: StateFlow<String?> = _error
    override fun clearError() { _error.value = null }

    override suspend fun start() { _invite.value = "ztorage://pair?fake=1" }
    override fun stop() { job?.cancel() }

    override suspend fun pair(uri: String): String? {
        if (!uri.startsWith("ztorage://")) return "Not a Ztorage invite"
        _peers.value += LinkPeer("p${_peers.value.size + 1}", "Paired device", true)
        return null
    }

    override fun send(peerId: String, paths: List<String>) {
        job?.cancel()
        job = scope.launch {
            val total = 100L * 1_048_576
            for (i in 1..20) { delay(150); _events.emit(LinkEvent.Progress(total * i / 20, total, paths.firstOrNull()?.substringAfterLast('/') ?: "file", 14L * 1_048_576)) }
            _events.emit(LinkEvent.Finished)
        }
    }

    override fun respond(offerId: String, accept: Boolean, destDir: String) {
        if (!accept) return
        job?.cancel()
        job = scope.launch {
            val total = 40L * 1_048_576
            for (i in 1..10) { delay(150); _events.emit(LinkEvent.Progress(total * i / 10, total, "incoming.bin", 20L * 1_048_576)) }
            _events.emit(LinkEvent.Finished)
        }
    }

    override fun cancel() { job?.cancel(); job = null }

    /** For previews/tests: pretend a peer offers files. */
    suspend fun simulateOffer(files: List<LinkFile>) { _events.emit(LinkEvent.Offer("o1", "Pixel 8", files)) }
}

/** The app's link engine: the Rust-backed repository once [install] ran, the fake only in previews/tests. */
object Links {
    private var real: LinkRepository? = null
    fun install(ctx: android.content.Context) { if (real == null) real = CoreLinkRepository(ctx.applicationContext) }
    val repo: LinkRepository get() = real ?: fake
    private val fake: LinkRepository by lazy { FakeLinkRepository() }
}
