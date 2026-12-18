package app.ztorage.mobile.data

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

private const val MB = 1_000_000L
private const val GB = 1_000 * MB
private const val DAY = 86_400_000L

/** In-memory sample data mirroring the design mockup. */
class FakeStorageRepository : StorageRepository {
    private val now = System.currentTimeMillis()
    private val tree = mutableMapOf<String, MutableList<FileItem>>()
    private val _version = MutableStateFlow(0)
    override val version: StateFlow<Int> = _version
    override val error: StateFlow<String?> = MutableStateFlow(null)
    override fun clearError() {}
    override val source = Source(LOCAL_ID, "Sample", true)
    override fun invalidate() { _version.value++ }
    private val unsupported = OpResult(failed = listOf("Not available in the sample repository"))
    override suspend fun upload(localPaths: List<String>, destDir: String) = unsupported
    override suspend fun download(paths: List<String>, localDir: String) = unsupported
    override suspend fun search(path: String, query: String, extensions: List<String>) =
        tree.values.flatten().filter { it.name.contains(query, true) }
    override suspend fun createFile(parent: String, name: String) = unsupported
    override suspend fun delete(paths: List<String>) = unsupported
    override suspend fun rename(path: String, newName: String) = unsupported
    override suspend fun copy(paths: List<String>, destDir: String) = unsupported
    override suspend fun move(paths: List<String>, destDir: String) = unsupported
    override suspend fun materialize(path: String): java.io.File? = null
    override fun file(path: String) = java.io.File(path)

    private fun dir(parent: String, name: String, files: Int, size: Long, ageDays: Int) =
        FileItem(name, join(parent, name), true, size, now - ageDays * DAY, childCount = files)

    private fun file(parent: String, name: String, size: Long, ageMin: Long) =
        FileItem(name, join(parent, name), false, size, now - ageMin * 60_000, name.substringAfterLast('.', ""))

    private fun join(parent: String, name: String) = if (parent == "/") "/$name" else "$parent/$name"

    init {
        val mp = "/Monthly Project"
        tree["/"] = mutableListOf(
            dir("/", "Monthly Project", 233, 877_900_000L, 1),
            dir("/", "Cansaas Document", 12, 340 * MB, 3),
            dir("/", "Design Assets", 48, 2 * GB, 9),
            file("/", "Project Proposal.docx", 8_800_000L, 10),
            file("/", "Q3 Budget Report.xlsx", 23_800_000L, 60 * 30),
            file("/", "Brand Guidelines.pdf", 12 * MB, 60 * 52),
            file("/", "Onboarding Notes.docx", 2 * MB, 60 * 80),
            file("/", "Launch Teaser.mov", 420 * MB, 60 * 120),
        )
        tree[mp] = mutableListOf(
            dir(mp, "Dashboard", 24, 120 * MB, 2),
            dir(mp, "Brainstorming Ideas", 15, 64 * MB, 4),
            dir(mp, "Team Project", 188, 560 * MB, 1),
            dir(mp, "Research", 9, 30 * MB, 6),
            dir(mp, "Invoices", 31, 18 * MB, 11),
            dir(mp, "Archive", 0, 0, 30),
            file(mp, "Proposal Project.docx", 4_800_000L, 120),
            file(mp, "Air Monitoring Dashboard.png", 299_000L, 400),
            file(mp, "Weather Landing Page.mov", 23 * MB, 900),
            file(mp, "Weather Monitoring.png", 4_800_000L, 1500),
            file(mp, "Aura - Health & Fitness.mov", 1_200_000_000L, 2600),
            file(mp, "Finance SaaS Landing.png", 76 * MB, 3200),
        )
    }

    private fun children(path: String) = tree.getOrPut(path) { mutableListOf() }

    private fun all(path: String): List<FileItem> =
        children(path).flatMap { if (it.isDir) listOf(it) + all(it.path) else listOf(it) }

    override suspend fun usage() = StorageUsage(
        used = 198 * GB,
        total = 256 * GB,
        slices = listOf(
            UsageSlice(Category.Documents, 22 * GB),
            UsageSlice(Category.Videos, 31 * GB),
            UsageSlice(Category.Photos, 60 * GB),
            UsageSlice(Category.Musics, 38 * GB),
            UsageSlice(Category.Archives, 14 * GB),
            UsageSlice(Category.Other, 33 * GB),
        ),
    )

    override suspend fun folders() = children("/").filter { it.isDir }.take(2)

    override suspend fun recent() = tree.values.flatten().filter { !it.isDir }.sortedByDescending { it.modified }.take(6)

    override suspend fun list(path: String): FolderListing {
        val items = children(path)
        val name = if (path == "/") "All Files" else path.substringAfterLast('/')
        return FolderListing(path, name, items.filter { it.isDir }, items.filter { !it.isDir })
    }

    override suspend fun detail(path: String): FolderDetail {
        val items = children(path)
        val self = tree[path.substringBeforeLast('/').ifEmpty { "/" }]?.firstOrNull { it.path == path }
        val inner = all(path)
        return FolderDetail(
            path = path,
            name = path.substringAfterLast('/').ifEmpty { "All Files" },
            // Sample folders carry a nominal size/count (the mockup numbers); computed totals otherwise.
            size = self?.size ?: inner.sumOf { it.size },
            folderCount = items.count { it.isDir },
            fileCount = self?.childCount ?: inner.count { !it.isDir },
            modified = self?.modified ?: now,
        )
    }

    override suspend fun createFolder(parent: String, name: String) {
        val clean = name.trim().ifEmpty { return }
        val list = children(parent)
        if (list.any { it.name.equals(clean, true) }) return
        list.add(dir(parent, clean, 0, 0, 0))
        _version.value++
    }
}
