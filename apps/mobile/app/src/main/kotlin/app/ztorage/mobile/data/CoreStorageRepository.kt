package app.ztorage.mobile.data

import android.os.Environment
import android.os.StatFs
import android.os.SystemClock
import java.io.File
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.ztorage_ffi.FfiEntry
import uniffi.ztorage_ffi.FfiItem
import uniffi.ztorage_ffi.FfiSummary
import uniffi.ztorage_ffi.Storage

private const val SCAN_ENTRIES = 3_000
private const val SCAN_DEPTH = 4
private const val SCAN_MS = 4_000L
private const val COUNT_FOLDERS = 60
private const val USAGE_FILES = 250_000
private const val USAGE_MS = 3_500L

/**
 * Any source through the Rust engine (UniFFI). App paths look like "/Documents/Project A" (root = "/"); the engine takes
 * the same path without the leading slash. [rootDir] is set for the phone's storage (null for cloud buckets): it enables
 * hidden-file filtering, java.io rename and "copy" via local download.
 */
open class EngineRepository(final override val source: Source, protected val core: Storage, protected val rootDir: File?) : StorageRepository {
    private val local = rootDir != null
    private val _version = MutableStateFlow(0)
    private val _error = MutableStateFlow<String?>(null)
    override val version: StateFlow<Int> = _version
    override val error: StateFlow<String?> = _error
    override fun invalidate() { _version.value++ }
    override fun clearError() { _error.value = null }

    protected fun rel(path: String) = path.trim('/')
    private fun abs(entryPath: String) = "/" + entryPath.trim('/')
    private fun join(dir: String, name: String) = abs(rel(dir) + "/" + name)
    private fun hidden(e: FfiEntry) = local && !Prefs.showHidden.value && e.name.startsWith(".")

    /** Runs [block] off the main thread; engine errors become [error] and [fallback]. */
    protected suspend fun <T> safe(fallback: T, block: suspend () -> T): T = withContext(Dispatchers.IO) {
        try { block() } catch (e: CancellationException) { throw e } catch (e: Exception) { _error.value = e.message ?: e.toString(); fallback }
    }

    /** Like [safe] for operations: failures become an [OpResult], its message goes to [error], and [version] bumps. */
    private suspend fun op(block: suspend () -> OpResult): OpResult {
        val r = safe(null) { block() } ?: OpResult(failed = listOf(_error.value ?: "Failed"))
        r.message()?.let { _error.value = it }
        _version.value++
        return r
    }

    private suspend fun entries(path: String) = core.list(rel(path)).filterNot(::hidden)

    private fun FfiEntry.toItem(childCount: Int = 0) = FileItem(
        name, abs(path), isDir, size.toLong(), (modified ?: 0L) * 1000, // engine gives epoch seconds
        if (isDir) "" else name.substringAfterLast('.', "").lowercase(), childCount,
    )

    /** Folders get a real child count on the phone (first [COUNT_FOLDERS]); otherwise (and for cloud) the cheap `peek` (max 3). */
    private suspend fun withCounts(list: List<FfiEntry>): List<FileItem> = coroutineScope {
        var n = 0
        list.map { e ->
            if (!e.isDir) return@map async { e.toItem() }
            val full = local && n++ < COUNT_FOLDERS
            async { e.toItem(if (full) core.list(e.path).count { !hidden(it) } else core.peek(e.path).toInt()) }
        }.map { it.await() }
    }

    /** Breadth-first walk, bounded by depth, entry count and time; on the phone skips hidden entries and `Android/`. */
    protected suspend fun scan(path: String): List<FfiEntry> {
        val out = ArrayList<FfiEntry>()
        withTimeoutOrNull(SCAN_MS) {
            var level = listOf(path)
            var depth = 0
            while (level.isNotEmpty() && depth < SCAN_DEPTH && out.size < SCAN_ENTRIES) {
                val next = ArrayList<String>()
                for (dir in level) {
                    for (e in runCatching { entries(dir) }.getOrDefault(emptyList())) {
                        if (out.size >= SCAN_ENTRIES) break
                        if (e.isDir) { if (!(local && dir == "/" && e.name == "Android")) next += abs(e.path) }
                        out += e
                    }
                }
                level = next; depth++
            }
        }
        return out
    }

    override suspend fun folders(): List<FolderItem> = safe(emptyList()) {
        val top = entries("/").filter { it.isDir && !(local && it.name == "Android") }.sortedByDescending { it.modified ?: 0L }.take(2)
        withCounts(top)
    }

    override suspend fun recent(): List<FileItem> = safe(emptyList()) {
        scan("/").filter { !it.isDir }.sortedByDescending { it.modified ?: 0L }.take(20).map { it.toItem() }
    }

    override suspend fun list(path: String): FolderListing = safe(FolderListing(path, nameOf(path), emptyList(), emptyList())) {
        val items = withCounts(entries(path))
        FolderListing(path, nameOf(path), items.filter { it.isDir }, items.filter { !it.isDir })
    }

    private fun nameOf(path: String) = if (rel(path).isEmpty()) "All Files" else rel(path).substringAfterLast('/')

    override suspend fun detail(path: String): FolderDetail = safe(FolderDetail(path, nameOf(path), 0, 0, 0, 0)) {
        val all = scan(path) // bounded: very large folders report a lower bound
        val modified = if (rel(path).isEmpty()) 0L else (stats(listOf(path))[path]?.modified ?: 0L) * 1000
        FolderDetail(path, nameOf(path), all.filter { !it.isDir }.sumOf { it.size.toLong() },
            all.count { it.isDir }, all.count { !it.isDir }, modified)
    }

    override suspend fun usage(): StorageUsage = safe(StorageUsage(0, 1, emptyList())) { estimateUsage() }

    /** Cloud default: the bounded engine scan; [StorageUsage.total] is 0 (unknown). Slices are an ESTIMATE from the scanned files. */
    protected open suspend fun estimateUsage(): StorageUsage {
        val bytes = HashMap<Category, Long>()
        scan("/").filter { !it.isDir }.forEach { bytes.merge(categoryOf(it.name), it.size.toLong(), Long::plus) }
        return StorageUsage(bytes.values.sum(), 0, slices(bytes, bytes.values.sum()))
    }

    protected fun slices(bytes: Map<Category, Long>, used: Long): List<UsageSlice> {
        val known = listOf(Category.Documents, Category.Photos, Category.Videos, Category.Musics, Category.Archives).map { UsageSlice(it, bytes[it] ?: 0L) }
        return known + UsageSlice(Category.Other, (used - known.sumOf { it.bytes }).coerceAtLeast(0L))
    }

    override suspend fun search(path: String, query: String, extensions: List<String>): List<FileItem> = safe(emptyList()) {
        core.search(rel(path), query.trim(), extensions).filterNot(::hidden).map { it.toItem() }
    }

    /** Entries for [paths] (keyed by the given path), listing each parent once. Missing entries map to null. */
    private suspend fun stats(paths: List<String>): Map<String, FfiEntry?> {
        val byParent = HashMap<String, List<FfiEntry>>()
        return paths.associateWith { p ->
            val parent = rel(p).substringBeforeLast('/', "")
            byParent.getOrPut(parent) { core.list(parent) }.firstOrNull { rel(it.path) == rel(p) }
        }
    }

    private fun badName(name: String) = name.isBlank() || name.contains('/') || name == "." || name == ".."

    override suspend fun createFolder(parent: String, name: String) {
        val clean = name.trim().trim('/').ifEmpty { return }
        op { core.makeDir(rel("$parent/$clean")); OpResult(1) }
    }

    override suspend fun createFile(parent: String, name: String): OpResult {
        val clean = name.trim()
        if (badName(clean)) return OpResult(failed = listOf("Invalid file name"))
        val dir = File(Transfers.tmp, "new-" + System.nanoTime()).apply { mkdirs() }
        try {
            val f = File(dir, clean)
            return if (withContext(Dispatchers.IO) { f.createNewFile() }) upload(listOf(f.path), parent) else OpResult(failed = listOf("Can't create $clean"))
        } finally { dir.deleteRecursively() }
    }

    override suspend fun delete(paths: List<String>): OpResult = op {
        val st = stats(paths)
        var done = 0
        val failed = ArrayList<String>()
        for (p in paths) try { core.delete(listOf(FfiItem(rel(p), st[p]?.isDir ?: false))); done++ } catch (e: CancellationException) { throw e } catch (e: Exception) { failed += "${nameOf(p)}: ${e.message}" }
        OpResult(done, failed = failed)
    }

    /** Moves one entry; throws if the target exists or the move is invalid. The phone tries java.io rename first (instant, same volume). */
    protected open suspend fun moveOne(from: String, to: String, isDir: Boolean) {
        if (rootDir != null && !File(rootDir, rel(to)).exists() && File(rootDir, rel(from)).renameTo(File(rootDir, rel(to)))) return
        core.move(rel(from), rel(to), isDir)
    }

    private suspend fun moveAll(pairs: List<Pair<String, String>>): OpResult {
        val st = stats(pairs.map { it.first })
        var done = 0
        val skipped = ArrayList<String>()
        val failed = ArrayList<String>()
        for ((from, to) in pairs) {
            if (rel(from) == rel(to)) { skipped += nameOf(to); continue }
            try { moveOne(from, to, st[from]?.isDir ?: false); done++ } catch (e: CancellationException) { throw e } catch (e: Exception) {
                val m = e.message.orEmpty()
                if (m.contains("already exists")) skipped += nameOf(to) else failed += "${nameOf(from)}: $m"
            }
        }
        return OpResult(done, skipped, failed)
    }

    override suspend fun rename(path: String, newName: String): OpResult {
        val clean = newName.trim()
        if (badName(clean)) return OpResult(failed = listOf("Invalid name"))
        return op { moveAll(listOf(path to join(rel(path).substringBeforeLast('/', ""), clean))) }
    }

    override suspend fun move(paths: List<String>, destDir: String): OpResult =
        op { moveAll(paths.map { it to join(destDir, nameOf(it)) }) }

    private fun intoItself(paths: List<String>, destDir: String) =
        paths.firstOrNull { rel(destDir) == rel(it) || rel(destDir).startsWith(rel(it) + "/") }

    override suspend fun copy(paths: List<String>, destDir: String): OpResult {
        intoItself(paths, destDir)?.let { return OpResult(failed = listOf("${nameOf(it)}: can't copy a folder into itself")) }
        if (rootDir != null) return download(paths, File(rootDir, rel(destDir)).path) // the engine streams fs -> fs and skips existing
        val tmp = File(Transfers.tmp, "copy-" + System.nanoTime()).apply { mkdirs() }
        try { // cloud: download + upload (the engine has no server-side copy)
            val d = download(paths, tmp.path)
            val u = upload(tmp.listFiles().orEmpty().map { it.path }, destDir)
            return OpResult(u.done, d.skipped + u.skipped, d.failed + u.failed)
        } finally { tmp.deleteRecursively() }
    }

    /** One engine call per top-level item so progress and cancel work between items. */
    private suspend fun runTransfer(label: String, names: List<String>, sizes: List<Long>, one: suspend (Int) -> FfiSummary): OpResult =
        withContext(Dispatchers.IO) {
            Transfers.mutex.withLock {
                Transfers.cancelled = false
                var st = TransferState(true, label, "", 0, sizes.sum(), 0, names.size)
                Transfers.state.value = st
                var done = 0
                val skipped = ArrayList<String>()
                val failed = ArrayList<String>()
                try {
                    for (i in names.indices) {
                        if (Transfers.cancelled) break
                        Transfers.state.value = st.copy(current = names[i])
                        try {
                            val s = one(i)
                            done += s.done.toInt()
                            if (s.skipped > 0u) skipped += names[i]
                            failed += s.failed
                        } catch (e: CancellationException) { throw e } catch (e: Exception) { failed += "${names[i]}: ${e.message}" }
                        st = st.copy(bytesDone = st.bytesDone + sizes[i], filesDone = i + 1, failed = failed.toList())
                        Transfers.state.value = st
                    }
                } finally { Transfers.state.value = st.copy(active = false, current = "") }
                OpResult(done, skipped, failed)
            }
        }

    override suspend fun upload(localPaths: List<String>, destDir: String): OpResult = op {
        runTransfer("Uploading", localPaths.map { File(it).name }, localPaths.map { File(it).walkTopDown().filter { f -> f.isFile }.sumOf { f -> f.length() } }) {
            core.upload(listOf(localPaths[it]), rel(destDir))
        }
    }

    override suspend fun download(paths: List<String>, localDir: String): OpResult = op {
        val st = stats(paths)
        runTransfer("Downloading", paths.map(::nameOf), paths.map { st[it]?.size?.toLong() ?: 0L }) {
            core.download(listOf(FfiItem(rel(paths[it]), st[paths[it]]?.isDir ?: false)), localDir)
        }
    }

    override fun file(path: String) = File(rootDir!!, rel(path))
    override suspend fun materialize(path: String): File? = file(path).takeIf { it.exists() }
}

/** The phone's shared storage. */
class CoreStorageRepository : EngineRepository(
    Source(LOCAL_ID, "This phone", true),
    Storage("fs", mapOf("root" to Environment.getExternalStorageDirectory().path)),
    Environment.getExternalStorageDirectory(),
) {
    /**
     * Used/total are exact (StatFs). Category slices are an ESTIMATE: a java.io breadth-first walk bounded by file count
     * and time (hidden dirs and `Android/` skipped) groups bytes by extension; whatever it did not reach counts as "Other".
     */
    override suspend fun estimateUsage(): StorageUsage {
        val root = rootDir!!
        val fs = StatFs(root.path)
        val used = fs.totalBytes - fs.availableBytes
        val bytes = HashMap<Category, Long>()
        val deadline = SystemClock.elapsedRealtime() + USAGE_MS
        val queue = ArrayDeque<File>().apply { add(root) }
        var files = 0
        while (queue.isNotEmpty() && files < USAGE_FILES && SystemClock.elapsedRealtime() < deadline) {
            val dir = queue.removeFirst()
            for (f in dir.listFiles().orEmpty()) {
                if (f.isDirectory) { if (!f.name.startsWith(".") && !(dir == root && f.name == "Android")) queue += f }
                else { bytes.merge(categoryOf(f.name), f.length(), Long::plus); files++ }
            }
        }
        return StorageUsage(used, fs.totalBytes, slices(bytes, used))
    }
}
