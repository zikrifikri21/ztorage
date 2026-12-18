package app.ztorage.mobile.data

import android.os.Environment
import android.os.StatFs
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import uniffi.ztorage_ffi.FfiEntry
import uniffi.ztorage_ffi.Storage

private const val SCAN_ENTRIES = 3_000
private const val SCAN_DEPTH = 4
private const val SCAN_MS = 4_000L
private const val COUNT_FOLDERS = 60

/**
 * Phone storage through the Rust engine (UniFFI). App paths look like "/Documents/Project A" (root = "/");
 * the engine takes the same path without the leading slash.
 */
class CoreStorageRepository : StorageRepository {
    private val rootDir = Environment.getExternalStorageDirectory()
    private val core by lazy { Storage("fs", mapOf("root" to rootDir.path)) }
    private val _version = MutableStateFlow(0)
    private val _error = MutableStateFlow<String?>(null)
    override val version: StateFlow<Int> = _version
    override val error: StateFlow<String?> = _error

    private fun rel(path: String) = path.trim('/')
    private fun abs(entryPath: String) = "/" + entryPath.trim('/')
    private fun hidden(e: FfiEntry) = e.name.startsWith(".")

    /** Runs [block] off the main thread; engine errors become [error] and [fallback]. */
    private suspend fun <T> safe(fallback: T, block: suspend () -> T): T = withContext(Dispatchers.IO) {
        try { block() } catch (e: Exception) { _error.value = e.message ?: e.toString(); fallback }
    }

    private suspend fun entries(path: String) = core.list(rel(path)).filterNot(::hidden)

    private fun FfiEntry.toItem(childCount: Int = 0) = FileItem(
        name, abs(path), isDir, size.toLong(), (modified ?: 0L) * 1000, // engine gives epoch seconds

        if (isDir) "" else name.substringAfterLast('.', "").lowercase(), childCount,
    )

    /** Folders get a real direct-child count (engine list); beyond [COUNT_FOLDERS] folders the cheap `peek` (max 3) is used. */
    private suspend fun withCounts(list: List<FfiEntry>): List<FileItem> = coroutineScope {
        var n = 0
        list.map { e ->
            if (!e.isDir) return@map async { e.toItem() }
            val full = n++ < COUNT_FOLDERS
            async { e.toItem(if (full) core.list(e.path).count { !hidden(it) } else core.peek(e.path).toInt()) }
        }.map { it.await() }
    }

    /** Breadth-first walk, bounded by depth, entry count and time; skips hidden entries and `Android/`. */
    private suspend fun scan(path: String): List<FfiEntry> {
        val out = ArrayList<FfiEntry>()
        withTimeoutOrNull(SCAN_MS) {
            var level = listOf(path)
            var depth = 0
            while (level.isNotEmpty() && depth < SCAN_DEPTH && out.size < SCAN_ENTRIES) {
                val next = ArrayList<String>()
                for (dir in level) {
                    for (e in runCatching { entries(dir) }.getOrDefault(emptyList())) {
                        if (out.size >= SCAN_ENTRIES) break
                        if (e.isDir) { if (!(dir == "/" && e.name == "Android")) next += abs(e.path) }
                        out += e
                    }
                }
                level = next; depth++
            }
        }
        return out
    }

    override suspend fun folders(): List<FolderItem> = safe(emptyList()) {
        val top = entries("/").filter { it.isDir && it.name != "Android" }.sortedByDescending { it.modified ?: 0L }.take(2)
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
        val parent = rel(path).substringBeforeLast('/', "")
        val modified = if (rel(path).isEmpty()) 0L else
            (core.list(parent).firstOrNull { abs(it.path) == "/" + rel(path) }?.modified ?: 0L) * 1000
        FolderDetail(path, nameOf(path), all.filter { !it.isDir }.sumOf { it.size.toLong() },
            all.count { it.isDir }, all.count { !it.isDir }, modified)
    }

    /** Used/total are exact (StatFs). Category slices are an ESTIMATE: bytes of files found by a bounded scan, grouped by extension. */
    override suspend fun usage(): StorageUsage = safe(StorageUsage(0, 1, emptyList())) {
        val fs = StatFs(rootDir.path)
        val total = fs.totalBytes
        val used = total - fs.availableBytes
        val bytes = HashMap<Category, Long>()
        scan("/").filter { !it.isDir }.forEach { bytes.merge(category(it.name), it.size.toLong(), Long::plus) }
        val known = Category.entries.filter { it != Category.Other }.map { UsageSlice(it, bytes[it] ?: 0L) }
        // The scan covers a fraction of the disk; everything not attributed is "Other" so slices add up to `used`.
        val other = (used - known.sumOf { it.bytes }).coerceAtLeast(0L)
        StorageUsage(used, total, known + UsageSlice(Category.Other, other))
    }

    private fun category(name: String) = when (name.substringAfterLast('.', "").lowercase()) {
        "doc", "docx", "xls", "xlsx", "ppt", "pptx", "pdf", "txt", "csv", "odt", "md" -> Category.Documents
        "mp4", "mov", "mkv", "avi", "webm", "3gp" -> Category.Videos
        "png", "jpg", "jpeg", "gif", "webp", "heic", "bmp" -> Category.Photos
        "mp3", "wav", "flac", "m4a", "ogg", "aac" -> Category.Musics
        else -> Category.Other
    }

    override suspend fun createFolder(parent: String, name: String) {
        val clean = name.trim().trim('/').ifEmpty { return }
        safe(Unit) { core.makeDir(rel("$parent/$clean")); _version.value++ }
    }

    override suspend fun upload(localPaths: List<String>, destDir: String) {
        safe(Unit) {
            val s = core.upload(localPaths, rel(destDir))
            if (s.failed.isNotEmpty()) _error.value = "Upload failed: ${s.failed.first()}"
            _version.value++
        }
    }

    override fun file(path: String) = java.io.File(rootDir, rel(path))

    override fun clearError() { _error.value = null }
}
