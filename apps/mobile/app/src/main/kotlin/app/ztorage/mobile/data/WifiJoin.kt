package app.ztorage.mobile.data

import android.content.Context
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.net.wifi.WifiNetworkSpecifier
import android.os.Build
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import java.net.Inet4Address
import kotlin.coroutines.resume

/**
 * Joins a hotspot named in a pairing QR and routes this app's traffic over it (the phone's normal Wi-Fi is left alone).
 * Android asks the user to confirm. The link lasts while the callback stays registered, so it is kept until the next join.
 */
object WifiJoin {
    private var held: ConnectivityManager.NetworkCallback? = null

    /** Lets go of a hotspot joined by an earlier scan, so the next pairing uses the phone's normal Wi-Fi. */
    fun release(ctx: Context) {
        val cm = ctx.applicationContext.getSystemService(ConnectivityManager::class.java)
        held?.let { runCatching { cm.unregisterNetworkCallback(it) } }
        held = null
        cm.bindProcessToNetwork(null)
    }

    /** Null on success, otherwise a message for the user. */
    suspend fun join(ctx: Context, ssid: String, pass: String): String? {
        if (Build.VERSION.SDK_INT < 29) return "Joining a hotspot needs Android 10 or newer. Join \"$ssid\" in Wi-Fi settings first."
        val cm = ctx.applicationContext.getSystemService(ConnectivityManager::class.java)
        held?.let { runCatching { cm.unregisterNetworkCallback(it) } }
        held = null
        cm.bindProcessToNetwork(null)
        val spec = WifiNetworkSpecifier.Builder().setSsid(ssid).setWpa2Passphrase(pass).build()
        val req = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .removeCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET).setNetworkSpecifier(spec).build()
        val failed = withTimeoutOrNull(40_000) {
            suspendCancellableCoroutine<String> { c ->
                var net: Network? = null
                // "available" fires before DHCP finishes: wait until the network has an IPv4 address, or pairing dials into nothing
                fun ready(lp: LinkProperties?) {
                    val n = net ?: return
                    if (lp?.linkAddresses?.any { it.address is Inet4Address } == true && c.isActive) {
                        cm.bindProcessToNetwork(n)
                        c.resume("")
                    }
                }
                val cb = object : ConnectivityManager.NetworkCallback() {
                    override fun onAvailable(network: Network) { net = network; ready(cm.getLinkProperties(network)) }
                    override fun onLinkPropertiesChanged(network: Network, lp: LinkProperties) { net = network; ready(lp) }
                    override fun onUnavailable() { if (c.isActive) c.resume("Couldn't join \"$ssid\"") }
                    override fun onLost(network: Network) { cm.bindProcessToNetwork(null) }
                }
                held = cb
                cm.requestNetwork(req, cb)
                c.invokeOnCancellation { runCatching { cm.unregisterNetworkCallback(cb) } }
            }
        } ?: "Timed out joining \"$ssid\""
        return failed.ifEmpty { null } // "" = joined; withTimeoutOrNull's own null can only mean a timeout
    }
}
