package app.ztorage.mobile.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Base64
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.ServerSocket
import java.net.URL
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom
import kotlin.coroutines.coroutineContext
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.job
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Result of a Google sign-in: the account email and the long-lived refresh token the engine needs. */
class GoogleToken(val email: String, val refreshToken: String)

/**
 * Google Drive sign-in, same flow as the desktop app: the user's own OAuth client of type "Desktop app", system browser,
 * loopback redirect (http://127.0.0.1:port) and PKCE. Cancelling the calling coroutine closes the listener.
 */
object GoogleAuth {
    private const val AUTH = "https://accounts.google.com/o/oauth2/v2/auth"
    private const val TOKEN = "https://oauth2.googleapis.com/token"
    private const val USERINFO = "https://openidconnect.googleapis.com/v1/userinfo"
    private const val SCOPE = "https://www.googleapis.com/auth/drive openid email" // full scope: drive.file cannot see existing files
    private const val WAIT_MS = 180_000

    private fun random() = Base64.encodeToString(ByteArray(32).also { SecureRandom().nextBytes(it) }, Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
    private fun enc(s: String) = URLEncoder.encode(s, "UTF-8")

    suspend fun signIn(ctx: Context, clientId: String, clientSecret: String): GoogleToken = withContext(Dispatchers.IO) {
        val server = ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).apply { soTimeout = WAIT_MS }
        coroutineContext.job.invokeOnCompletion { runCatching { server.close() } }
        server.use {
            val redirect = "http://127.0.0.1:${server.localPort}"
            val verifier = random()
            val state = random()
            val challenge = Base64.encodeToString(MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray()), Base64.URL_SAFE or Base64.NO_PADDING or Base64.NO_WRAP)
            val url = "$AUTH?" + listOf(
                "client_id" to clientId, "redirect_uri" to redirect, "response_type" to "code", "scope" to SCOPE, "access_type" to "offline",
                "prompt" to "consent select_account", "state" to state, "code_challenge" to challenge, "code_challenge_method" to "S256",
            ).joinToString("&") { (k, v) -> "$k=${enc(v)}" }
            ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            val code = try { waitForCode(server, state) } catch (e: java.net.SocketTimeoutException) { throw Exception("Sign-in timed out. Try again.") }
            val tok = whenOnline { post(TOKEN, mapOf("code" to code, "client_id" to clientId, "client_secret" to clientSecret, "redirect_uri" to redirect, "grant_type" to "authorization_code", "code_verifier" to verifier)) }
            val access = tok.optString("access_token")
            val refresh = tok.optString("refresh_token")
            if (access.isEmpty() || refresh.isEmpty()) throw Exception("Google refused the sign-in: " + tok.optString("error_description", tok.optString("error", "no refresh token returned")))
            val info = whenOnline { (URL(USERINFO).openConnection() as HttpURLConnection).run { setRequestProperty("Authorization", "Bearer $access"); JSONObject(inputStream.bufferedReader().readText()) } }
            GoogleToken(info.optString("email", "Google Drive"), refresh)
        }
    }

    /**
     * The browser hands the code back while this app is still in the background, where HyperOS/MIUI and battery savers cut its
     * network (DNS fails). The request never reached Google, so retrying until the user is back in the app is safe.
     */
    private suspend fun <T> whenOnline(block: () -> T): T {
        repeat(90) { try { return block() } catch (_: java.net.UnknownHostException) { delay(1_000) } }
        return block()
    }

    private fun post(url: String, form: Map<String, String>): JSONObject {
        val c = URL(url).openConnection() as HttpURLConnection
        c.requestMethod = "POST"; c.doOutput = true
        c.outputStream.use { it.write(form.entries.joinToString("&") { (k, v) -> "$k=${enc(v)}" }.toByteArray()) }
        val body = (if (c.responseCode < 400) c.inputStream else c.errorStream).bufferedReader().readText()
        return JSONObject(body)
    }

    /** Serves the browser redirect and returns the authorization code; requests without a code (favicon, probes) are ignored. */
    private fun waitForCode(server: ServerSocket, state: String): String {
        while (true) {
            server.accept().use { s ->
                val line = s.getInputStream().bufferedReader().readLine().orEmpty()
                val q = Uri.parse("http://localhost" + line.split(" ").getOrElse(1) { "/" })
                val code = q.getQueryParameter("code")
                val err = q.getQueryParameter("error")
                val (msg, result) = when {
                    code != null && q.getQueryParameter("state") == state -> "Signed in. Return to Ztorage." to Result.success(code)
                    code != null -> "Sign-in rejected." to Result.failure(Exception("Sign-in rejected (state mismatch)."))
                    err != null -> "Sign-in cancelled." to Result.failure(Exception("Google sign-in failed: $err"))
                    else -> "" to null
                }
                val html = "<!doctype html><meta charset=utf-8><meta name=viewport content='width=device-width'><body style=\"font:18px system-ui;margin:3rem\">$msg"
                s.getOutputStream().write("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\nContent-Length: ${html.toByteArray().size}\r\n\r\n$html".toByteArray())
                if (result != null) return result.getOrThrow()
            }
        }
    }
}
