package app.ztorage.mobile.data

/** A file or folder entry. [size] is bytes (for folders: total of contents), [modified] is epoch millis. */
data class FileItem(
    val name: String,
    val path: String,
    val isDir: Boolean,
    val size: Long,
    val modified: Long,
    val extension: String = "",
    /** Direct children for folders, 0 for files. */
    val childCount: Int = 0,
)

typealias FolderItem = FileItem

data class UsageSlice(val category: Category, val bytes: Long)

/** [Messages] is unused (always absent from [StorageUsage.slices]); kept only so older UI code compiles. */
enum class Category { Documents, Videos, Messages, Photos, Musics, Archives, Other }

fun categoryOf(fileName: String): Category = when (fileName.substringAfterLast('.', "").lowercase()) {
    "doc", "docx", "xls", "xlsx", "ppt", "pptx", "pdf", "txt", "csv", "odt", "ods", "odp", "rtf", "md", "epub" -> Category.Documents
    "mp4", "mov", "mkv", "avi", "webm", "3gp", "m4v" -> Category.Videos
    "png", "jpg", "jpeg", "gif", "webp", "heic", "heif", "bmp", "svg", "raw", "dng" -> Category.Photos
    "mp3", "wav", "flac", "m4a", "ogg", "aac", "opus" -> Category.Musics
    "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "tgz" -> Category.Archives
    else -> Category.Other
}

data class StorageUsage(val used: Long, val total: Long, val slices: List<UsageSlice>)

data class FolderListing(val path: String, val name: String, val folders: List<FileItem>, val files: List<FileItem>)

data class FolderDetail(
    val path: String,
    val name: String,
    val size: Long,
    val folderCount: Int,
    val fileCount: Int,
    val modified: Long,
)

/** Where files live: the phone ([LOCAL_ID]) or a cloud connection id. */
data class Source(val id: String, val name: String, val isLocal: Boolean)

const val LOCAL_ID = "local"

/** Outcome of a file operation. Never thrown: [failed] holds readable "name: reason" lines, [skipped] names left untouched (already exist). */
data class OpResult(val done: Int = 0, val skipped: List<String> = emptyList(), val failed: List<String> = emptyList()) {
    val ok get() = failed.isEmpty() && skipped.isEmpty()
    /** One readable line for a snackbar, or null when everything succeeded. */
    fun message(): String? = when {
        failed.isNotEmpty() -> failed.first() + if (failed.size > 1) " (+${failed.size - 1} more)" else ""
        skipped.isNotEmpty() -> "${skipped.first()} already exists" + if (skipped.size > 1) " (+${skipped.size - 1} more skipped)" else ""
        else -> null
    }
}

/**
 * Progress of the running upload/download/copy. Granularity is one top-level item (the engine reports no per-byte
 * progress over FFI): [bytesTotal] sums file sizes (folders count 0), [bytesDone] advances when an item finishes.
 */
data class TransferState(
    val active: Boolean = false,
    val label: String = "",
    val current: String = "",
    val bytesDone: Long = 0,
    val bytesTotal: Long = 0,
    val filesDone: Int = 0,
    val filesTotal: Int = 0,
    val failed: List<String> = emptyList(),
)

enum class ClipMode { Copy, Cut }

/** Copied/cut items waiting for paste. [paths] are app paths inside [sourceId]. */
data class ClipboardState(val mode: ClipMode, val sourceId: String, val paths: List<String>)
