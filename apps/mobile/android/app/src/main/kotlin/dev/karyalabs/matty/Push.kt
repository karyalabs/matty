package dev.karyalabs.matty

import android.content.Context
import android.util.Base64
import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.security.GeneralSecurityException
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec
import org.json.JSONException
import org.json.JSONObject

/** Hears from Google, also when the app is not running. */
class PushService : FirebaseMessagingService() {
    override fun onMessageReceived(message: RemoteMessage) {
        message.data["m"]?.let(Push(this)::take)
    }

    @Deprecated("Firebase's newer way does not give the token that servers are told.")
    override fun onNewToken(token: String) = Notifications.renewed(token)
}

/**
 * What servers send while the app is closed (docs/notifications.md). They
 * encrypt it with the account's key, which only they and this phone have, so
 * neither Karya Labs nor Google can read what they pass on.
 */
class Push(private val context: Context) {
    /** The accounts' keys in base64. They have to be here without Flutter. */
    private val keys = context.getSharedPreferences("push", Context.MODE_PRIVATE)

    /** Null when the app was built without Firebase (push.properties). */
    private val messaging
        get() = FirebaseApp.getApps(context).firstOrNull()?.let { FirebaseMessaging.getInstance() }

    val isSetUp get() = messaging != null

    /** What Google calls the app on this phone, or null when it does not say. */
    fun token(told: (String?) -> Unit) {
        val messaging = messaging ?: return told(null)
        // One that is about to go would still be the answer.
        @Suppress("DEPRECATION")
        forgetting.continueWithTask { messaging.token }
            .addOnCompleteListener { told(if (it.isSuccessful) it.result else null) }
    }

    /** Nothing arrives any more, until [token] is asked for again. */
    fun forget() {
        @Suppress("DEPRECATION")
        messaging?.let { forgetting = it.deleteToken() }
    }

    /** The key of an account, which is made the first time. */
    fun key(account: String): String = keys.getString(account, null) ?: run {
        val made = ByteArray(32).also(SecureRandom()::nextBytes)
        Base64.encodeToString(made, Base64.NO_WRAP)
            .also { keys.edit().putString(account, it).commit() }
    }

    /**
     * Where the accounts' servers are, as JSON with `url` and `secret`: what
     * a proxy before the server asks for, or empty. A server can send only
     * which message a notification is about, and then the words are fetched
     * from it. Nothing here signs anyone in.
     */
    private val servers = context.getSharedPreferences("push-servers", Context.MODE_PRIVATE)

    fun keepServer(account: String, url: String, secret: String) {
        val server = JSONObject().put("url", url).put("secret", secret).toString()
        if (servers.getString(account, null) != server) {
            servers.edit().putString(account, server).commit()
        }
    }

    /** Forgets the keys and servers of every other account. */
    fun keep(accounts: List<*>) {
        for (kept in listOf(keys, servers)) {
            val gone = kept.all.keys.filter { it !in accounts }
            if (gone.isNotEmpty()) kept.edit().apply { gone.forEach(::remove) }.commit()
        }
    }

    /** Does what a server's message says, if it is for an account that is here. */
    fun take(message: String) {
        val sealed = try {
            Base64.decode(message, Base64.DEFAULT)
        } catch (_: IllegalArgumentException) {
            return
        }
        val (account, said) = keys.all.firstNotNullOfOrNull { (account, key) ->
            open(sealed, key as String)?.let { account to it }
        } ?: return
        fun word(key: String) = said.opt(key) as? String ?: ""
        // The account whose key it is, so that no server speaks for another's.
        val about = Shown.KEYS.associateWith(::word) + ("account" to account)
        when (word("type")) {
            "message" -> {
                if (Notifications.isShowing(about)) return
                // A server that keeps the words to itself sends what fetches
                // them. One that cannot be reached in time gets no more said.
                val ticket = word("fetch")
                val fetched = if (ticket.isEmpty()) said else fetch(account, ticket)
                val title = fetched?.optString("title").orEmpty()
                val body = if (fetched == null) "New message" else fetched.optString("body")
                val words = mapOf(
                    "title" to title.ifEmpty { "Matty" },
                    "body" to body,
                    "words" to body,
                    "sound" to said.opt("sound"),
                )
                Shown(context).show(words, about)
            }
            "clear" -> Shown(context).remove { Shown.agree(about, it) }
        }
    }

    /**
     * What the account's server says a ticket is for: the same as a message,
     * sealed with the same key. Null when it does not answer so. Not on the
     * main thread.
     */
    private fun fetch(account: String, ticket: String): JSONObject? {
        val key = keys.getString(account, null) ?: return null
        var asked: HttpURLConnection? = null
        return try {
            val server = JSONObject(servers.getString(account, null) ?: return null)
            val url = server.getString("url").trimEnd('/') +
                "/plugins/dev.karyalabs.matty/api/v1/note?t=" + URLEncoder.encode(ticket, "UTF-8")
            asked = (URL(url).openConnection() as HttpURLConnection).apply {
                connectTimeout = FETCH_WAIT
                readTimeout = FETCH_WAIT
                useCaches = false
                instanceFollowRedirects = false
                val secret = server.optString("secret")
                if (secret.isNotEmpty()) setRequestProperty("X-Mattermost-Preauth-Secret", secret)
            }
            if (asked.responseCode != HttpURLConnection.HTTP_OK) return null
            val answer = ByteArrayOutputStream()
            asked.inputStream.use { stream ->
                val some = ByteArray(4096)
                while (answer.size() <= FETCH_MOST) {
                    val read = stream.read(some)
                    if (read < 0) break
                    answer.write(some, 0, read)
                }
            }
            val sealed = Base64.decode(JSONObject(answer.toString("UTF-8")).getString("data"), Base64.DEFAULT)
            open(sealed, key)
        } catch (_: IOException) {
            null
        } catch (_: JSONException) {
            null
        } catch (_: IllegalArgumentException) {
            null
        } catch (_: SecurityException) {
            null
        } finally {
            asked?.disconnect()
        }
    }

    /** Null when it is not for this key. The nonce comes before the rest. */
    private fun open(sealed: ByteArray, key: String): JSONObject? {
        if (sealed.size < NONCE) return null
        return try {
            val secret = SecretKeySpec(Base64.decode(key, Base64.DEFAULT), "AES")
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.DECRYPT_MODE, secret, GCMParameterSpec(128, sealed, 0, NONCE))
            JSONObject(String(cipher.doFinal(sealed, NONCE, sealed.size - NONCE)))
        } catch (_: GeneralSecurityException) {
            null
        } catch (_: JSONException) {
            null
        }
    }

    private companion object {
        const val NONCE = 12

        /** Google gives a message about ten seconds in all. */
        const val FETCH_WAIT = 4000
        const val FETCH_MOST = 16 * 1024

        /** Until Google has forgotten the last token. */
        var forgetting: Task<Void> = Tasks.forResult(null)
    }
}
