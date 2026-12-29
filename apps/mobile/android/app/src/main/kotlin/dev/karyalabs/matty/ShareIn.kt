package dev.karyalabs.matty

import android.app.Activity
import android.content.ClipData
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.Parcelable
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.IOException
import java.util.UUID
import kotlin.concurrent.thread

/** Takes what another app shares to the one MainActivity there is. */
class ShareActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        Shared.from(intent)?.let { shared ->
            val main = shared.into(Intent(this, MainActivity::class.java))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            try {
                startActivity(Intent(main).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
            } catch (_: SecurityException) {
                // The other app did not let Matty read the files. Matty says so.
                startActivity(main)
            }
        }
        finish()
    }
}

/** What one app shared: words, and where its files are. */
private class Shared(val text: String, val files: List<Uri>) {
    fun into(intent: Intent): Intent {
        intent.action = Intent.ACTION_SEND_MULTIPLE
        intent.putExtra(Intent.EXTRA_TEXT, text)
        intent.putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(files))
        // Android lets the next activity read only what is in here.
        files.forEach { file ->
            val item = ClipData.Item(file)
            intent.clipData?.addItem(item) ?: run {
                intent.clipData = ClipData("Files", arrayOf("*/*"), item)
            }
        }
        return intent
    }

    companion object {
        /** Null when nothing was shared. Any app can have made the intent. */
        @Suppress("DEPRECATION")
        fun from(intent: Intent): Shared? = try {
            val files: List<Parcelable?>? = when (intent.action) {
                Intent.ACTION_SEND -> listOf(intent.getParcelableExtra(Intent.EXTRA_STREAM))
                Intent.ACTION_SEND_MULTIPLE ->
                    intent.getParcelableArrayListExtra<Parcelable>(Intent.EXTRA_STREAM).orEmpty()
                else -> null
            }
            val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT)?.toString().orEmpty()
            files?.let { Shared(text, it.filterIsInstance<Uri>()) }
                ?.takeIf { it.text.isNotBlank() || it.files.isNotEmpty() }
        } catch (_: RuntimeException) {
            null
        }
    }
}

/** What lib/sharing.dart asks of the phone, and what it hears back. */
class ShareIn(private val context: Context, messenger: BinaryMessenger) {
    private val channel = MethodChannel(messenger, "matty/share")
    private val copies = File(context.cacheDir, "shared")
    private var waiting: Shared? = null

    init {
        // Those from last time. Nothing shows them anymore.
        val old = copies.listFiles().orEmpty()
        thread { old.forEach { it.deleteRecursively() } }
        channel.setMethodCallHandler { call, answer ->
            when (call.method) {
                "waiting" -> answer.success(waiting != null)
                "take" -> {
                    val shared = waiting
                    waiting = null
                    val count = call.argument<Number>("count")!!.toInt()
                    val size = call.argument<Number>("size")!!.toLong()
                    thread {
                        val taken = shared?.let { take(it, count, size) }
                        Handler(Looper.getMainLooper()).post { answer.success(taken) }
                    }
                }
                else -> answer.notImplemented()
            }
        }
    }

    fun arrived(intent: Intent) {
        waiting = Shared.from(intent) ?: return
        channel.invokeMethod("shared", null)
    }

    /**
     * Copies up to [count] files of at most [size] bytes. The others come with
     * their name and size only, and Matty says why they stay out.
     */
    private fun take(shared: Shared, count: Int, size: Long): Map<String, Any> {
        val files = mutableListOf<Map<String, Any>>()
        var copied = 0
        var unread = 0
        for (uri in shared.files) {
            try {
                if (!isForeign(uri)) throw IOException("not a file of another app")
                val (name, said) = describe(uri)
                if (said > size || copied == count) {
                    files += mapOf("name" to name, "size" to said)
                    continue
                }
                val copy = File(File(copies, UUID.randomUUID().toString()), name)
                val length = copy(uri, copy, size)
                files += mapOf("name" to name, "size" to length) +
                    if (length > size) emptyMap() else mapOf("path" to copy.path)
                if (length <= size) copied++
            } catch (_: IOException) {
                unread++
            } catch (_: RuntimeException) {
                // Such as a SecurityException, or whatever broke in the other app.
                unread++
            }
        }
        return mapOf("text" to shared.text, "files" to files, "unread" to unread)
    }

    /**
     * Whether another app has the file. A file:// address, or one of Matty's
     * own providers, could name what Matty keeps for itself.
     */
    private fun isForeign(uri: Uri): Boolean {
        if (uri.scheme != ContentResolver.SCHEME_CONTENT) return false
        // Another user's comes as 10@authority.
        val authority = uri.authority?.substringAfterLast('@') ?: return false
        val provider = context.packageManager.resolveContentProvider(authority, 0)
        return provider?.packageName != context.packageName
    }

    /** What the other app calls the file, and how large it says it is. */
    private fun describe(uri: Uri): Pair<String, Long> {
        var name: String? = null
        var size = 0L
        val columns = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        context.contentResolver.query(uri, columns, null, null, null)?.use { row ->
            if (!row.moveToFirst()) return@use
            val nameAt = row.getColumnIndex(OpenableColumns.DISPLAY_NAME)
            val sizeAt = row.getColumnIndex(OpenableColumns.SIZE)
            if (nameAt >= 0) name = row.getString(nameAt)
            if (sizeAt >= 0 && !row.isNull(sizeAt)) size = row.getLong(sizeAt)
        }
        return named(name.orEmpty(), context.contentResolver.getType(uri)) to size
    }

    /** A name that stays in its folder and says what kind of file it is. */
    private fun named(name: String, type: String?): String {
        val plain = name.substringAfterLast('/')
            .filterNot { it.isISOControl() }
            .trim(' ', '.')
            .takeLast(120)
            .ifEmpty { "File" }
        if ('.' in plain) return plain
        val kind = MimeTypeMap.getSingleton().getExtensionFromMimeType(type) ?: return plain
        return "$plain.$kind"
    }

    /** Gives the length, and stops once that is more than [most]. */
    private fun copy(from: Uri, to: File, most: Long): Long {
        to.parentFile!!.mkdirs()
        var length = 0L
        val input = context.contentResolver.openInputStream(from) ?: throw IOException("no file")
        input.use {
            to.outputStream().use { output ->
                val part = ByteArray(64 * 1024)
                while (length <= most) {
                    val read = input.read(part)
                    if (read < 0) break
                    output.write(part, 0, read)
                    length += read
                }
            }
        }
        if (length > most) to.parentFile!!.deleteRecursively()
        return length
    }
}
