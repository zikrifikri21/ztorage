package app.ztorage.mobile.data

import android.content.Context
import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import java.util.UUID
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.json.JSONArray
import org.json.JSONObject
import uniffi.ztorage_ffi.Storage

enum class ConnectionKind { S3, DigitalOcean, CustomS3, Google }

/** A saved S3-compatible bucket. [endpoint] may be blank for AWS S3 and is derived for DigitalOcean Spaces. */
data class Connection(
    val name: String,
    val kind: ConnectionKind,
    val endpoint: String,
    val region: String,
    val bucket: String,
    val id: String = UUID.randomUUID().toString(),
)

/** S3: access/secret key. Google Drive: [accessKey]=OAuth client id, [secretKey]=client secret, [extra]=refresh token. */
data class Credentials(val accessKey: String, val secretKey: String, val extra: String = "")

/** The OpenDAL service this connection talks to. */
internal val Connection.scheme get() = if (kind == ConnectionKind.Google) "gdrive" else "s3"

internal fun Connection.options(c: Credentials): Map<String, String> = if (kind == ConnectionKind.Google)
    mapOf("client_id" to c.accessKey, "client_secret" to c.secretKey, "refresh_token" to c.extra)
else buildMap {
    put("bucket", bucket.trim())
    put("region", region.trim().ifEmpty { "us-east-1" })
    put("access_key_id", c.accessKey.trim())
    put("secret_access_key", c.secretKey.trim())
    val ep = if (kind == ConnectionKind.DigitalOcean) "https://${region.trim()}.digitaloceanspaces.com" else endpoint.trim()
    if (ep.isNotEmpty()) put("endpoint", ep)
}

/** AES-GCM with a non-exportable Android Keystore key. Output = base64(iv + ciphertext). */
private object SecretBox {
    private const val ALIAS = "ztorage_connections"
    private fun key(): SecretKey {
        val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
            init(KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build())
            generateKey()
        }
    }
    fun seal(plain: String): String {
        val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.ENCRYPT_MODE, key()) }
        return Base64.encodeToString(c.iv + c.doFinal(plain.toByteArray()), Base64.NO_WRAP)
    }
    fun open(sealed: String): String {
        val b = Base64.decode(sealed, Base64.NO_WRAP)
        val c = Cipher.getInstance("AES/GCM/NoPadding").apply { init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, b, 0, 12)) }
        return String(c.doFinal(b, 12, b.size - 12))
    }
}

/**
 * Cloud connections. Metadata and Keystore-encrypted keys are kept in app-private SharedPreferences ("connections").
 * Call [init] once at start (MainActivity), like Prefs.init.
 */
object ConnectionStore {
    private var sp: SharedPreferences? = null
    private val _connections = MutableStateFlow<List<Connection>>(emptyList())
    val connections: StateFlow<List<Connection>> = _connections

    fun init(ctx: Context) {
        if (sp != null) return
        sp = ctx.applicationContext.getSharedPreferences("connections", Context.MODE_PRIVATE)
        _connections.value = runCatching { read().map { it.first } }.getOrDefault(emptyList())
    }

    /** The Google OAuth client the user entered once, reused for every Google account. */
    fun googleApp(): Pair<String, String>? = runCatching {
        val o = JSONObject(SecretBox.open(sp!!.getString("gapp", null)!!)); o.getString("id") to o.getString("secret")
    }.getOrNull()

    fun saveGoogleApp(id: String, secret: String) {
        sp?.edit()?.putString("gapp", SecretBox.seal(JSONObject().put("id", id).put("secret", secret).toString()))?.apply()
    }

    fun get(id: String) = _connections.value.firstOrNull { it.id == id }

    /** Decrypted keys, or null if missing/unreadable (e.g. the Keystore key was wiped). */
    internal fun credentials(id: String): Credentials? = runCatching { read().first { it.first.id == id }.second }.getOrNull()

    private fun read(): List<Pair<Connection, Credentials>> {
        val arr = JSONArray(sp?.getString("list", "[]") ?: "[]")
        return (0 until arr.length()).map { arr.getJSONObject(it) }.mapNotNull { o ->
            runCatching {
                Connection(o.getString("name"), ConnectionKind.valueOf(o.getString("kind")), o.getString("endpoint"),
                    o.getString("region"), o.getString("bucket"), o.getString("id")) to
                    Credentials(SecretBox.open(o.getString("ak")), SecretBox.open(o.getString("sk")), o.optString("ex").takeIf { it.isNotEmpty() }?.let { SecretBox.open(it) } ?: "")
            }.getOrNull()
        }
    }

    private fun write(list: List<Pair<Connection, Credentials>>) {
        val arr = JSONArray()
        list.forEach { (c, k) ->
            arr.put(JSONObject().put("id", c.id).put("name", c.name).put("kind", c.kind.name).put("endpoint", c.endpoint)
                .put("region", c.region).put("bucket", c.bucket).put("ak", SecretBox.seal(k.accessKey)).put("sk", SecretBox.seal(k.secretKey)).put("ex", if (k.extra.isEmpty()) "" else SecretBox.seal(k.extra)))
        }
        sp!!.edit().putString("list", arr.toString()).apply()
        _connections.value = list.map { it.first }
    }

    /** Verifies the credentials by listing the bucket root (like the desktop's add_connection). Null = OK, else a readable error. */
    suspend fun test(c: Connection, creds: Credentials): String? = withContext(Dispatchers.IO) {
        if (c.kind == ConnectionKind.Google) { if (creds.extra.isBlank()) return@withContext "Sign in with Google first" }
        else when {
            c.bucket.isBlank() -> return@withContext "Enter the bucket name"
            creds.accessKey.isBlank() || creds.secretKey.isBlank() -> return@withContext "Enter the access key and secret key"
            c.kind != ConnectionKind.S3 && c.region.isBlank() && c.endpoint.isBlank() -> return@withContext "Enter the region or endpoint"
        }
        try {
            withTimeout(20_000) { Storage(c.scheme, c.options(creds)).list("") }
            null
        } catch (e: kotlinx.coroutines.TimeoutCancellationException) {
            "Could not connect: timed out"
        } catch (e: Exception) {
            "Could not connect: ${e.message ?: e}"
        }
    }

    /** Tests, then saves. Returns null on success, else the readable error (nothing is saved). */
    suspend fun add(c: Connection, creds: Credentials): String? {
        if (sp == null) return "Connections are not initialised"
        c.name.isBlank().let { if (it) return "Enter a name" }
        test(c, creds)?.let { return it }
        return withContext(Dispatchers.IO) {
            try { write(read() + (c to creds)); null } catch (e: Exception) { "Could not save the connection: ${e.message ?: e}" }
        }
    }

    fun remove(id: String) {
        if (sp == null) return
        runCatching { write(read().filterNot { it.first.id == id }) }
    }
}
