package app.ztorage.mobile.data

import android.Manifest
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.core.app.NotificationCompat
import androidx.core.content.ContextCompat
import app.ztorage.mobile.MainActivity
import app.ztorage.mobile.R

/** Result notifications for transfers, so a finished or failed one is seen even when the app is in the background. */
class LinkNotifier(private val ctx: Context) {
    private val nm = ctx.getSystemService(NotificationManager::class.java)
    private var seq = 100

    init { nm.createNotificationChannel(NotificationChannel(CHANNEL, "Transfer results", NotificationManager.IMPORTANCE_DEFAULT)) }

    fun offer(from: String, files: Int) = post("$from wants to send you $files file${if (files == 1) "" else "s"}", "Open Ztorage to accept or decline")
    fun sent(to: String) = post("Sent to $to", "The other device has verified and saved the files")
    fun received(from: String) = post("Received from $from", "Saved to Downloads/Ztorage")
    fun failed(message: String) = post("Transfer failed", message)

    private fun post(title: String, text: String) {
        if (ContextCompat.checkSelfPermission(ctx, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
        val open = PendingIntent.getActivity(ctx, 0, Intent(ctx, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE)
        nm.notify(seq++, NotificationCompat.Builder(ctx, CHANNEL).setSmallIcon(R.mipmap.ic_launcher).setContentTitle(title).setContentText(text)
            .setContentIntent(open).setAutoCancel(true).build())
    }

    private companion object { const val CHANNEL = "link_result" }
}
