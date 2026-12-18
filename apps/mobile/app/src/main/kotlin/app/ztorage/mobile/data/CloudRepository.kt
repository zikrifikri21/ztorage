package app.ztorage.mobile.data

import java.io.File
import uniffi.ztorage_ffi.Storage

/** One S3-compatible bucket (AWS S3, DigitalOcean Spaces, MinIO, R2...) through the engine's "s3" scheme, or a Google Drive account through "gdrive". */
class CloudRepository(conn: Connection, creds: Credentials) : EngineRepository(
    Source(conn.id, conn.name, false), Storage(conn.scheme, conn.options(creds)), null,
) {
    private val cacheDir = File(Transfers.tmp, "cloud-" + conn.id)

    /** Where [materialize] puts a downloaded copy (mirrors the cloud path). */
    override fun file(path: String) = File(cacheDir, rel(path))

    override suspend fun materialize(path: String): File? {
        val f = file(path)
        f.delete() // downloads skip existing files, so drop a stale copy first
        f.parentFile?.mkdirs()
        download(listOf(path), f.parent!!)
        return f.takeIf { it.isFile }
    }
}
