package app.ztorage.mobile

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import app.ztorage.mobile.data.Links
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** Keeps the process (and the link listener) alive while the user wants to receive in the background. */
class LinkService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val nm = getSystemService(NotificationManager::class.java)
        nm.createNotificationChannel(NotificationChannel(CHANNEL, "Ztorage Link", NotificationManager.IMPORTANCE_LOW))
        val n: Notification = NotificationCompat.Builder(this, CHANNEL)
            .setSmallIcon(R.mipmap.ic_launcher).setContentTitle("Ztorage Link").setContentText("Ready to receive files from your paired devices")
            .setOngoing(true).setSilent(true).build()
        ServiceCompat.startForeground(this, 1, n, if (android.os.Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0)
        scope.launch { Links.repo.start() }
        return START_STICKY
    }

    override fun onDestroy() { scope.cancel() }

    companion object {
        private const val CHANNEL = "link"
        fun set(ctx: Context, on: Boolean) {
            val i = Intent(ctx, LinkService::class.java)
            if (on) runCatching { ContextCompat.startForegroundService(ctx, i) } else ctx.stopService(i)
        }
    }
}
