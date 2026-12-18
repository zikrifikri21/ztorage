package app.ztorage.mobile.data

import android.content.Context
import android.net.Uri
import androidx.core.content.FileProvider
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.sync.Mutex
import uniffi.ztorage_ffi.cancelTransfers

/** App paths are "/a/b" inside one source; "/" is the root. Every method reports problems via [error] / [OpResult], never by throwing. */
interface StorageRepository {
    val source: Source

    /** Bumps whenever contents change, so view models can reload. */
    val version: StateFlow<Int>
    fun invalidate()

    suspend fun usage(): StorageUsage
    suspend fun folders(): List<FolderItem>
    suspend fun recent(): List<FileItem>
    suspend fun list(path: String): FolderListing
    suspend fun detail(path: String): FolderDetail
    /** Recursive search under [path] by name substring and/or extensions (no dot); the engine stops after 500 hits. */
    suspend fun search(path: String, query: String, extensions: List<String> = emptyList()): List<FileItem>

    suspend fun createFolder(parent: String, name: String)
    /** Creates an empty file; skipped (not overwritten) if the name exists. */
    suspend fun createFile(parent: String, name: String): OpResult
    suspend fun delete(paths: List<String>): OpResult
    suspend fun rename(path: String, newName: String): OpResult
    /** Within this source. Existing targets are never overwritten: they are reported in [OpResult.skipped]. */
    suspend fun copy(paths: List<String>, destDir: String): OpResult
    suspend fun move(paths: List<String>, destDir: String): OpResult

    /** Phone files (absolute paths) -> [destDir] in this source. Existing targets are skipped. */
    suspend fun upload(localPaths: List<String>, destDir: String): OpResult
    /** Items of this source -> a directory on the phone (absolute path). Existing targets are skipped. */
    suspend fun download(paths: List<String>, localDir: String): OpResult
    /** Progress of the running transfer (shared by all sources: only one runs at a time). */
    val transfer: StateFlow<TransferState> get() = Transfers.state
    fun cancelTransfers() = Transfers.cancel()

    /** The on-device file behind an app path (for cloud: the cache location, filled by [materialize]). */
    fun file(path: String): File
    /** A readable local file for [path]: the file itself on the phone, a cached download for cloud. Null on error. */
    suspend fun materialize(path: String): File?

    /** Last readable error from the engine, shown by the UI. */
    val error: StateFlow<String?>
    fun clearError()
}

/** Serialises transfers (the engine's cancel flag is global) and publishes their progress. */
object Transfers {
    val state = MutableStateFlow(TransferState())
    val mutex = Mutex()
    /** App cache dir on Android (java.io.tmpdir): temp copies and cloud downloads live here. */
    val tmp = File(System.getProperty("java.io.tmpdir") ?: ".")
    @Volatile var cancelled = false
    fun cancel() { cancelled = true; cancelTransfers() }
}

/** Copy/cut buffer for the paste flow. */
object Clipboard {
    private val _state = MutableStateFlow<ClipboardState?>(null)
    val state: StateFlow<ClipboardState?> = _state
    fun copy(source: Source, paths: List<String>) { _state.value = ClipboardState(ClipMode.Copy, source.id, paths) }
    fun cut(source: Source, paths: List<String>) { _state.value = ClipboardState(ClipMode.Cut, source.id, paths) }
    fun clear() { _state.value = null }
}

/** Content URI for sharing/opening a local [file] via FileProvider (`${packageName}.files`). */
fun fileProviderUri(context: Context, file: File): Uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)

/** Shareable URI for any source's file (cloud files are downloaded to the cache first). Null on error. */
suspend fun StorageRepository.shareUri(context: Context, path: String): Uri? = materialize(path)?.let { fileProviderUri(context, it) }

/** Registry of sources. Call [ConnectionStore.init] once at start (like Prefs.init) so cloud connections load. */
object Repository {
    /** The phone's storage (kept for existing callers). */
    val storage: StorageRepository by lazy { CoreStorageRepository() }

    private val clouds = HashMap<String, CloudRepository>()

    /** Phone first, then every cloud connection. */
    val sources: StateFlow<List<Source>> by lazy {
        ConnectionStore.connections.map { list -> listOf(storage.source) + list.map { Source(it.id, it.name, false) } }
            .stateIn(CoroutineScope(SupervisorJob() + Dispatchers.Default), SharingStarted.Eagerly, listOf(storage.source))
    }

    /** The repository of a cloud connection, or null if it is gone / its secrets cannot be read. */
    @Synchronized fun cloud(id: String): StorageRepository? {
        clouds[id]?.let { return it }
        val conn = ConnectionStore.get(id) ?: run { clouds.remove(id); return null }
        val creds = ConnectionStore.credentials(id) ?: return null
        return runCatching { CloudRepository(conn, creds) }.getOrNull()?.also { clouds[id] = it }
    }

    fun repo(sourceId: String): StorageRepository? = if (sourceId == LOCAL_ID) storage else cloud(sourceId)

    /**
     * Pastes the [Clipboard] into [destDir] of [dest]. Same source: engine/java copy or move. Across sources: download to a
     * temp dir, upload, and (cut) delete the originals only if everything arrived. Clears the clipboard after a cut.
     */
    suspend fun paste(dest: StorageRepository, destDir: String): OpResult {
        val clip = Clipboard.state.value ?: return OpResult()
        val src = repo(clip.sourceId) ?: return OpResult(failed = listOf("Source is no longer available"))
        val cut = clip.mode == ClipMode.Cut
        val r = if (src.source.id == dest.source.id) {
            if (cut) src.move(clip.paths, destDir) else src.copy(clip.paths, destDir)
        } else {
            val tmp = File(Transfers.tmp, "paste-" + System.nanoTime()).apply { mkdirs() }
            try {
                val d = src.download(clip.paths, tmp.path)
                val u = dest.upload(tmp.listFiles().orEmpty().map { it.path }, destDir)
                val all = OpResult(u.done, d.skipped + u.skipped, d.failed + u.failed)
                if (cut && all.ok) src.delete(clip.paths).let { all.copy(failed = it.failed) } else all
            } finally { tmp.deleteRecursively() }
        }
        if (cut && r.failed.isEmpty()) Clipboard.clear()
        src.invalidate(); dest.invalidate()
        return r
    }
}
