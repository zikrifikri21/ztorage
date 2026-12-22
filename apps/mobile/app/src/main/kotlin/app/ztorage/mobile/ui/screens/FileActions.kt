package app.ztorage.mobile.ui.screens

import android.content.Context
import android.content.Intent
import android.os.Environment
import android.webkit.MimeTypeMap
import app.ztorage.mobile.data.FileItem
import app.ztorage.mobile.data.OpResult
import app.ztorage.mobile.data.Repository
import app.ztorage.mobile.data.StorageRepository
import app.ztorage.mobile.data.shareUri
import app.ztorage.mobile.ui.ShellActions
import app.ztorage.mobile.ui.components.MenuItem
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import java.io.File

/** Operations outlive the screen that started them (leaving the folder must not cancel a paste or download). */
private val opScope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

/** Cloud files/folders are downloaded here: /sdcard/Download/Ztorage. */
private fun downloadDir() = File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "Ztorage").apply { mkdirs() }

fun openItem(host: ShellActions, repo: StorageRepository, f: FileItem) =
    if (f.isDir) host.openFolder(repo.source.id, f.path) else host.openFile(repo.source.id, f.path)

/** The menu behind a ⋮ or a folder long-press. [onSelect] adds "Select" (selection mode). */
fun fileMenu(ctx: Context, host: ShellActions, repo: StorageRepository, f: FileItem, onSelect: (() -> Unit)? = null): List<MenuItem> = buildList {
    onSelect?.let { add(MenuItem("Select", onClick = it)) }
    add(MenuItem("Open") { openItem(host, repo, f) })
    if (repo.source.isLocal) add(MenuItem("Send with Ztorage") { host.sendToDevice(listOf(f.path)) })
    if (repo.source.isLocal && !f.isDir) add(MenuItem("Share") { share(ctx, host, repo, listOf(f.path)) })
    if (!repo.source.isLocal) add(MenuItem("Download to phone") { download(host, repo, listOf(f.path)) })
    add(MenuItem("Rename") { rename(host, repo, f) })
    add(MenuItem("Delete") { delete(host, repo, listOf(f.path)) })
    add(MenuItem("Details") { host.showDetail(repo.source.id, f.path) })
}

fun share(ctx: Context, host: ShellActions, repo: StorageRepository, paths: List<String>, then: () -> Unit = {}) {
    val app = ctx.applicationContext
    opScope.launch {
        val uris = paths.mapNotNull { repo.shareUri(app, it) }
        if (uris.isEmpty()) return@launch host.toast("Could not share")
        val mime = paths.singleOrNull()?.let { MimeTypeMap.getSingleton().getMimeTypeFromExtension(it.substringAfterLast('.', "").lowercase()) } ?: "*/*"
        val send = if (uris.size == 1) Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0])
        else Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        send.setType(mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        app.startActivity(Intent.createChooser(send, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        then()
    }
}

fun download(host: ShellActions, repo: StorageRepository, paths: List<String>) {
    opScope.launch {
        host.toast("Downloading…")
        val r = repo.download(paths, downloadDir().path)
        host.toast(r.message() ?: "Saved ${r.done} to Download/Ztorage")
    }
}

fun rename(host: ShellActions, repo: StorageRepository, f: FileItem) =
    host.askName("Rename", "Name", f.name, "Rename") { name ->
        if (name != f.name) opScope.launch { repo.rename(f.path, name).message()?.let(host::toast) }
    }

fun delete(host: ShellActions, repo: StorageRepository, paths: List<String>, then: () -> Unit = {}) =
    host.confirm("Delete", "Delete ${if (paths.size == 1) "this item" else "${paths.size} items"}? This cannot be undone.", "Delete", true) {
        opScope.launch {
            val r = repo.delete(paths)
            host.toast(r.message() ?: "Deleted ${r.done}")
            then()
        }
    }

/** Pastes the clipboard into [dir] of [repo] (works across sources) and reports the counts. */
fun paste(host: ShellActions, repo: StorageRepository, dir: String) {
    opScope.launch {
        host.toast("Pasting…")
        host.toast(summary(Repository.paste(repo, dir)))
    }
}

private fun summary(r: OpResult) = buildString {
    append("Pasted ${r.done}")
    if (r.skipped.isNotEmpty()) append(" • ${r.skipped.size} skipped (already exist)")
    if (r.failed.isNotEmpty()) append(" • ${r.failed.size} failed: ${r.failed.first()}")
}
