package app.ztorage.mobile.data

import kotlinx.coroutines.flow.StateFlow

interface StorageRepository {
    /** Bumps whenever contents change, so view models can reload. */
    val version: StateFlow<Int>

    suspend fun usage(): StorageUsage
    suspend fun folders(): List<FolderItem>
    suspend fun recent(): List<FileItem>
    suspend fun list(path: String): FolderListing
    suspend fun detail(path: String): FolderDetail
    suspend fun createFolder(parent: String, name: String)
    /** Copies local files into [destDir] (engine upload). */
    suspend fun upload(localPaths: List<String>, destDir: String)
    /** The on-device file behind an app path (for opening with other apps). */
    fun file(path: String): java.io.File

    /** Last readable error from the engine, shown by the UI. */
    val error: StateFlow<String?>
    fun clearError()
}

/** The repository the app uses: the Rust engine over the phone's shared storage ([FakeStorageRepository] is for previews/tests). */
object Repository {
    val storage: StorageRepository by lazy { CoreStorageRepository() }
}
