package org.signalguilds.signal_guilds

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.DocumentsContract
import android.provider.MediaStore
import android.provider.OpenableColumns
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.UUID
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/**
 * The "signal_guilds/files" channel (see lib/attachments.dart): pick a file
 * or photo with the system picker, open or share a file from the cache,
 * open a web link, and a video's first frame. Only system UIs and a
 * read-only content provider, so no permissions. Notifications and voice
 * messages are in Notify.kt and Voice.kt, calls in Calls.kt.
 *
 * The Flutter engine isn't ours: it's the process's (Native.kt), so Dart
 * and the Signal connection outlive this window (Background.kt).
 */
class MainActivity : FlutterActivity() {
    private var pending: MethodChannel.Result? = null

    /** The open picker chooses several (the composers' +): its answer is a list. */
    private var pickMany = false
    /** It's for our own backup, which may be any size. */
    private var pickBackup = false
    private val io = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())
    private val asks = mutableMapOf<Int, (Boolean) -> Unit>()
    private var nextAsk = 0x5200

    override fun provideFlutterEngine(context: Context): FlutterEngine = Native.engine(context)

    // Swiping the app away leaves Dart running (when staying connected, the
    // service keeps the process; otherwise Android ends it).
    override fun shouldDestroyEngineWithHost(): Boolean = false

    override fun onCreate(savedInstanceState: Bundle?) {
        Native.host?.takeIf { it !== this }?.giveWay()
        Native.attach(this)
        super.onCreate(savedInstanceState)
        // Android remakes a window it ended from the intent that first
        // opened it: what that asked for was done then (a share was offered
        // again each time the app was started anew).
        val again = savedInstanceState != null || (intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0
        if (!again) arrived(intent)
    }

    /** What we were opened, or come back to, for: once each. */
    private fun arrived(intent: Intent) {
        takeLink(intent)?.let { if (linksHeard) files?.invokeMethod("link", it) else link = it }
        takeShare(intent)
        Native.notify?.opened(intent)
        callAction(intent)
        MapWidgets.opened(intent)
    }

    /**
     * Another window takes the app over: a link from the browser, say, with
     * a picker of ours open here (Android then starts a new one on top).
     * There's one Flutter engine, which goes with the new window, so Back
     * would come to an empty one. This closes, and its picker with it.
     */
    private fun giveWay() {
        if (pending != null) finishActivity(PICK)
        finish()
    }

    override fun onResume() {
        super.onResume()
        Native.attach(this)
        Native.setForeground(true)
        shake?.resumed(true)
    }

    // Only the app in front may look at the clipboard: a secret's clearing
    // waits for it (SecretCopy.kt).
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        SecretCopy.focused(this, hasFocus)
    }

    override fun onPause() {
        shake?.resumed(false)
        Native.setForeground(false)
        super.onPause()
    }

    override fun onDestroy() {
        // Dart outlives us: it isn't left waiting for a picker.
        pending?.success(null)
        pending = null
        Native.detach(this)
        super.onDestroy()
    }

    /** Answer, from a ring's notification. */
    private fun callAction(i: Intent?) {
        val action = i?.getStringExtra(Background.EXTRA_CALL_ACTION) ?: return
        i.removeExtra(Background.EXTRA_CALL_ACTION)
        Native.background?.callAction(action)
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        val messenger = flutterEngine.dartExecutor.binaryMessenger
        // Debug builds only: which screen to open for a screenshot, from
        // `am start --es sg_open <screen>` (iOS reads SG_OPEN instead).
        if ((applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0) {
            MethodChannel(messenger, "signal_guilds/debug").setMethodCallHandler { call, result ->
                when (call.method) {
                    "sgOpen" -> result.success(intent?.getStringExtra("sg_open") ?: "")
                    // What the clipboard holds, marks included (SecretCopy.kt), for the on-device tests.
                    "clipboard" -> result.success(SecretCopy.describe(this))
                    // The services that keep us up (HeldService.kt), for the on-device tests.
                    else -> if (!HeldCheck.handle(this, call, result)) result.notImplemented()
                }
            }
            // `--es sg_check sfu-tls`: calls' TLS to Signal's SFU (SignalTls.kt).
            if (intent?.getStringExtra("sg_check") == "sfu-tls") SignalTls.selfCheck(this, intent?.getStringExtra("sg_at"))
        }
        // Signal's spam check, in a web view of our own (Captcha.kt).
        Captcha.register(this, messenger)
        // View-once media: FLAG_SECURE while it shows, and its video player (ViewOnce.kt).
        ViewOnce.register(this, messenger)
        // Shake to open the debug log, while we're in front (Shake.kt).
        shake = Shake(this, messenger)
        Linking(this, MethodChannel(messenger, "signal_guilds/linking"))
        val filesChannel = MethodChannel(messenger, "signal_guilds/files")
        files = filesChannel
        filesChannel.setMethodCallHandler { call, result ->
            when (call.method) {
                "tempDir" -> result.success(AttachmentProvider.sharedDir(this).path)
                "outgoingDir" -> result.success(AttachmentProvider.outgoingDir(this).path)
                "pickerDir" -> result.success(AttachmentProvider.backupDir(this).path)
                "pick" -> pick(
                    call.argument<Boolean>("images") == true,
                    call.argument<Boolean>("media") == true,
                    call.argument<Boolean>("multiple") == true,
                    call.argument<Int>("max") ?: 1,
                    call.argument<Boolean>("backup") == true,
                    result,
                )
                "pickFolder" -> BackupFolder.pick(this, result)
                "pickContact" -> ContactPicker.pick(this, result)
                "openUrl" -> result.success(openUrl(call.argument<String>("url") ?: ""))
                // Text (an invite link) to the share sheet.
                "shareText" -> {
                    val text = call.argument<String>("text") ?: ""
                    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text)
                    startActivity(AppLock.apart(Intent.createChooser(send, null)))
                    result.success(null)
                }
                // A signal.group link we were opened with (then cleared).
                "launchLink" -> {
                    linksHeard = true
                    result.success(link)
                    link = null
                }
                // Something shared to us, once its files are copied in
                // (then it's gone); "shareReady" says when there is one.
                "takeShare" -> {
                    result.success(shared)
                    shared = null
                }
                // Android's API level: from 13 on, the system confirms a copy
                // itself, and we don't (core's copied.rs, lib/copied.dart).
                "sdkInt" -> result.success(Build.VERSION.SDK_INT)
                // A secret, marked sensitive and cleared after a while (SecretCopy.kt).
                "copySecret" -> {
                    SecretCopy.copy(this, call.argument<String>("text") ?: "", call.argument<Int>("clearAfterSecs"))
                    result.success(null)
                }
                // A picture copied in another app (ClipboardPictures.kt).
                "clipboardHasImage" -> result.success(ClipboardPictures.has(this))
                "clipboardImage" -> io.execute {
                    val r = try { ClipboardPictures.read(this) } catch (e: Exception) { null }
                    main.post { result.success(r) }
                }
                "thumbnail" -> {
                    val path = call.argument<String>("path") ?: ""
                    io.execute {
                        val png = try { thumbnail(path) } catch (e: Exception) { null }
                        main.post { result.success(png) }
                    }
                }
                // The image viewer's Save (lib/image_viewer.dart).
                "saveImage" -> {
                    val path = call.argument<String>("path") ?: ""
                    val mime = call.argument<String>("mime") ?: "image/png"
                    val name = call.argument<String>("name") ?: "picture"
                    io.execute {
                        val ok = try { saveImage(File(path), mime, name) } catch (e: Exception) { false }
                        main.post { result.success(ok) }
                    }
                }
                "open", "share" -> {
                    val path = call.argument<String>("path")
                    if (path == null) result.error("args", "path missing", null)
                    else hand(File(path), call.argument<String>("mime"), call.method == "share", result)
                }
                "saveCopy" -> saveCopy(File(call.argument<String>("path") ?: ""), result)
                else -> result.notImplemented()
            }
        }
    }

    private var files: MethodChannel? = null
    private var shake: Shake? = null

    /** A share from ShareActivity, ready for Dart's takeShare. */
    private var shared: Map<String, Any?>? = null

    /** A share, handed on by ShareActivity with its files already copied in. */
    private fun takeShare(i: Intent?) {
        if (i?.getBooleanExtra(ShareActivity.SHARED, false) != true) return
        @Suppress("UNCHECKED_CAST", "DEPRECATION")
        val picked = (i.getSerializableExtra(ShareActivity.FILES) as? ArrayList<HashMap<String, Any>>) ?: arrayListOf()
        shared = mapOf("text" to (i.getStringExtra(ShareActivity.TEXT) ?: ""), "files" to picked, "failed" to i.getIntExtra(ShareActivity.FAILED, 0))
        // Handled once, not again when the window comes back.
        i.removeExtra(ShareActivity.SHARED)
        files?.invokeMethod("shareReady", null)
    }

    /// An https://signal.group/ link from a VIEW intent, once.
    private fun takeLink(i: Intent?): String? {
        if (i?.action != Intent.ACTION_VIEW) return null
        val u = i.data ?: return null
        if (u.scheme != "https" || u.host != "signal.group") return null
        i.data = null
        return u.toString()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        arrived(intent)
        MoveIn.newIntent(intent)
    }

    /** Ask for a runtime permission; [done] gets whether it was granted. */
    fun askPermission(permission: String, done: (Boolean) -> Unit) = askPermissions(arrayOf(permission), done)

    /** Several in one question (precise location only comes with approximate); done says whether the first was allowed. */
    fun askPermissions(permissions: Array<String>, done: (Boolean) -> Unit) {
        val code = nextAsk++
        asks[code] = done
        requestPermissions(permissions, code)
    }

    private val results = mutableMapOf<Int, (Int, Intent?) -> Unit>()

    /** Start a system screen (the screen-capture consent) and hear back. */
    fun askActivity(intent: Intent, done: (Int, Intent?) -> Unit) {
        val code = nextAsk++
        results[code] = done
        try {
            startActivityForResult(intent, code)
        } catch (e: ActivityNotFoundException) {
            results.remove(code)
            done(Activity.RESULT_CANCELED, null)
        }
    }

    override fun onRequestPermissionsResult(requestCode: Int, permissions: Array<out String>, grantResults: IntArray) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        asks.remove(requestCode)?.invoke(grantResults.firstOrNull() == PackageManager.PERMISSION_GRANTED)
    }

    /** Web links only (a message's link preview), in the browser. */
    private fun openUrl(url: String): Boolean {
        val uri = Uri.parse(url)
        if (uri.scheme != "https" && uri.scheme != "http") return false
        return try {
            startActivity(AppLock.apart(Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)))
            true
        } catch (e: ActivityNotFoundException) {
            false
        }
    }

    /** A video's first frame as PNG (a GIF sent as video), from the cache. */
    private fun thumbnail(path: String): ByteArray? {
        val f = File(path)
        if (!f.isFile || !f.canonicalPath.startsWith(cacheDir.canonicalPath)) return null
        val r = MediaMetadataRetriever()
        try {
            r.setDataSource(f.path)
            val frame = r.getFrameAtTime(0) ?: return null
            val out = ByteArrayOutputStream()
            frame.compress(Bitmap.CompressFormat.PNG, 100, out)
            return out.toByteArray()
        } finally {
            r.release()
        }
    }

    /**
     * [images]: photos only; [media]: photos and videos; else any file.
     * [multiple]: several, up to [max] where the picker takes a limit (the
     * photo picker; core says how many may still wait), answered as
     * {files, failed}. [backup]: one of ours, of any size.
     */
    private fun pick(images: Boolean, media: Boolean, multiple: Boolean, max: Int, backup: Boolean, result: MethodChannel.Result) {
        if (pending != null) {
            result.error("busy", "A picker is already open", null)
            return
        }
        val photoPicker = (images || media) && Build.VERSION.SDK_INT >= 33
        val intent = if ((images || media) && Build.VERSION.SDK_INT >= 33) {
            // The photo picker offers videos too unless told otherwise.
            Intent(MediaStore.ACTION_PICK_IMAGES).apply {
                if (!media) type = "image/*"
                // It takes a limit above one, up to its own.
                if (multiple && max > 1) putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, minOf(max, MediaStore.getPickImagesMaxLimit()))
            }
        } else if (media) {
            Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*")
                .putExtra(Intent.EXTRA_MIME_TYPES, arrayOf("image/*", "video/*"))
        } else {
            Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType(if (images) "image/*" else "*/*")
        }
        // The documents picker has no limit: past what may wait, core says so.
        if (multiple && !photoPicker) intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        pickMany = multiple
        pickBackup = backup
        pending = result
        try {
            startActivityForResult(intent, PICK)
        } catch (e: ActivityNotFoundException) {
            pending = null
            result.error("no_picker", "No app can pick files", null)
        }
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        super.onActivityResult(requestCode, resultCode, data)
        results.remove(requestCode)?.let { return it(resultCode, data) }
        if (requestCode != PICK) return
        val result = pending ?: return
        pending = null
        val many = pickMany
        pickMany = false
        if (many) {
            // Several come as clip data, one alone as the data.
            val uris = ArrayList<Uri>()
            data?.clipData?.let { c -> for (i in 0 until c.itemCount) uris.add(c.getItemAt(i).uri) }
            if (uris.isEmpty()) data?.data?.let { uris.add(it) }
            if (resultCode != Activity.RESULT_OK || uris.isEmpty()) {
                result.success(null)
                return
            }
            io.execute {
                val files = ArrayList<Map<String, Any>>()
                var failed = 0
                // One that can't be read (or is over 100 MB) doesn't stop the rest.
                for (u in uris.distinct()) {
                    try {
                        files.add(copyIn(u))
                    } catch (e: Exception) {
                        failed++
                    }
                }
                main.post { result.success(mapOf("files" to files, "failed" to failed)) }
            }
            return
        }
        val uri = data?.data
        if (resultCode != Activity.RESULT_OK || uri == null) {
            result.success(null)
            return
        }
        val backup = pickBackup
        io.execute {
            try {
                val picked = copyIntoCache(this, uri, backup)
                main.post { result.success(picked) }
            } catch (e: Exception) {
                main.post { result.error("read_failed", e.message ?: "Couldn't read the file", null) }
            }
        }
    }

    /** Copy a picked document into the cache: the read grant ends with us. */
    private fun copyIn(uri: Uri): Map<String, Any> = copyIntoCache(this, uri)

    /** Open (ACTION_VIEW) or share (ACTION_SEND) a file from the shared cache. */
    /**
     * A picture from our shared cache into the gallery, Pictures/sigcord, as
     * Signal's Save does. Android 10+ only: before that it needs a storage
     * permission, so the caller offers the share sheet instead (false).
     */
    private fun saveImage(file: File, mime: String, name: String): Boolean {
        if (Build.VERSION.SDK_INT < 29 || !mime.startsWith("image/")) return false
        val dir = AttachmentProvider.sharedDir(this).canonicalPath
        if (!file.isFile || !file.canonicalPath.startsWith(dir + File.separator)) return false
        val values = android.content.ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, name)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, android.os.Environment.DIRECTORY_PICTURES + "/sigcord")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = contentResolver.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, values) ?: return false
        return try {
            val out = contentResolver.openOutputStream(uri) ?: throw java.io.IOException("no stream")
            out.use { o -> file.inputStream().use { it.copyTo(o) } }
            values.clear()
            values.put(MediaStore.MediaColumns.IS_PENDING, 0)
            // Out of pending, the picture takes its name. MediaStore numbers
            // a name that's there already, "name (1)" up to "name (31)", then
            // refuses it: every picture sent without a name is
            // "photo.jpg" (attachments.dart), so the 33rd Save of one
            // would open the share sheet. Then the name with the time in it.
            try {
                contentResolver.update(uri, values, null, null)
            } catch (e: IllegalStateException) {
                values.put(MediaStore.MediaColumns.DISPLAY_NAME, timed(name))
                contentResolver.update(uri, values, null, null)
            }
            true
        } catch (e: Exception) {
            contentResolver.delete(uri, null, null)
            false
        }
    }

    /** "photo.jpg" saved at 02:05:09 on 21 Dec 2026: "photo-20261221-020509.jpg". */
    private fun timed(name: String): String {
        val stamp = java.text.SimpleDateFormat("yyyyMMdd-HHmmss", java.util.Locale.US).format(java.util.Date())
        val dot = name.lastIndexOf('.')
        return if (dot > 0) "${name.substring(0, dot)}-$stamp${name.substring(dot)}" else "$name-$stamp"
    }

    private fun hand(file: File, mime: String?, share: Boolean, result: MethodChannel.Result) {
        val uri = AttachmentProvider.uriFor(this, file)
        if (uri == null || !file.isFile) {
            result.error("not_shared", "Only files in the app's shared cache can be opened", null)
            return
        }
        val type = mime?.takeIf { it.isNotBlank() } ?: AttachmentProvider.typeOf(file.name)
        val intent = if (share) {
            Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri)
        } else {
            Intent(Intent.ACTION_VIEW).setDataAndType(uri, type)
        }
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        intent.clipData = ClipData.newRawUri(file.name, uri)
        try {
            startActivity(AppLock.apart(if (share) Intent.createChooser(intent, null) else intent))
            result.success(true)
        } catch (e: ActivityNotFoundException) {
            // Nothing views this type: the caller offers sharing instead.
            result.success(false)
        }
    }

    /** A copy of one of our files to where the person says, which the share
     * sheet has no way to do: whether all of it got there, null if they
     * chose nowhere. */
    private fun saveCopy(file: File, result: MethodChannel.Result) {
        if (AttachmentProvider.uriFor(this, file) == null || !file.isFile) {
            result.error("not_shared", "Only files in the app's shared cache can be opened", null)
            return
        }
        val ask = Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
            .setType(AttachmentProvider.typeOf(file.name)).putExtra(Intent.EXTRA_TITLE, file.name)
        askActivity(ask) { code, data ->
            val to = data?.data
            if (code != RESULT_OK || to == null) {
                result.success(null)
                return@askActivity
            }
            val files = applicationContext.contentResolver
            // Not [io]'s: a big one takes a while, and that draws thumbnails.
            thread(name = "save-copy") {
                val all = try {
                    files.openOutputStream(to, "w")?.use { out -> file.inputStream().use { it.copyTo(out, 1 shl 16) } } == file.length()
                } catch (e: Exception) {
                    DebugLog.w("sigcord", "a copy wasn't saved: ${e.javaClass.simpleName}")
                    false
                }
                // Part of a backup is none.
                if (!all) try { DocumentsContract.deleteDocument(files, to) } catch (e: Exception) { }
                main.post { result.success(all) }
            }
        }
    }

    companion object {
        private const val PICK = 0x5167

        /** A link we were opened with, till Dart asks ("launchLink"); then
         * it hears of them itself. Not a window's: Dart outlives those. */
        private var link: String? = null
        private var linksHeard = false
        private const val MAX_BYTES = 100L * 1024 * 1024

        fun safeName(name: String): String {
            val n = name.replace(Regex("[/\\\\\u0000]"), "_").trim().trimStart('.')
            return (if (n.isEmpty()) "file" else n).take(120)
        }
    }
}
