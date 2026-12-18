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

enum class Category { Documents, Videos, Messages, Photos, Musics, Other }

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
