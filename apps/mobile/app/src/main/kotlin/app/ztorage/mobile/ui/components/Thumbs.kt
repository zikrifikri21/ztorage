package app.ztorage.mobile.ui.components

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import java.io.File

private val IMAGES = setOf("png", "jpg", "jpeg", "gif", "webp", "bmp", "heic")
private val VIDEOS = setOf("mp4", "mkv", "mov", "webm", "3gp")

/** Local files only: decoded straight from the phone's storage (a few ms), so no network-style placeholder is needed. */
fun hasThumb(ext: String) = ext.lowercase().let { it in IMAGES || it in VIDEOS }

private object Thumbs {
    private val cache = object : LruCache<String, Bitmap>(24 * 1024 * 1024) { override fun sizeOf(k: String, v: Bitmap) = v.byteCount }
    private val gate = Semaphore(3) // scrolling a big folder must not decode 50 photos at once

    suspend fun load(f: File, ext: String, px: Int): Bitmap? {
        val key = "${f.path}|${f.lastModified()}|$px"
        cache.get(key)?.let { return it }
        return gate.withPermit {
            withContext(Dispatchers.IO) { runCatching { if (ext.lowercase() in VIDEOS) video(f, px) else image(f, px) }.getOrNull() }
        }?.also { cache.put(key, it) }
    }

    private fun image(f: File, px: Int): Bitmap? {
        val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(f.path, o)
        if (o.outWidth <= 0) return null
        var s = 1
        while (o.outWidth / (s * 2) >= px && o.outHeight / (s * 2) >= px) s *= 2
        return BitmapFactory.decodeFile(f.path, BitmapFactory.Options().apply { inSampleSize = s })
    }

    private fun video(f: File, px: Int): Bitmap? {
        val r = MediaMetadataRetriever()
        return try { r.setDataSource(f.path); r.getFrameAtTime(1_000_000, MediaMetadataRetriever.OPTION_CLOSEST_SYNC)?.let { Bitmap.createScaledBitmap(it, px, px * it.height / it.width.coerceAtLeast(1), true) } } finally { r.release() }
    }
}

/** Draws [file]'s picture cropped to fill [modifier]; until it is decoded (or if it can't be) [fallback] is shown. */
@Composable
fun FileThumb(file: File, ext: String, px: Int, modifier: Modifier, fallback: @Composable () -> Unit) {
    val bmp by produceState<Bitmap?>(null, file.path, file.lastModified()) { value = Thumbs.load(file, ext, px) }
    val b = bmp
    if (b == null) fallback() else Image(b.asImageBitmap(), null, modifier, contentScale = ContentScale.Crop)
}
