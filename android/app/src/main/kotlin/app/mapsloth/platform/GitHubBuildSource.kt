package app.mapsloth.platform

import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager.NameNotFoundException
import androidx.core.content.FileProvider
import app.mapsloth.bridge.Build
import app.mapsloth.bridge.BuildSource
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.security.DigestInputStream
import java.security.MessageDigest

/** The released app and the test app beside it (ADR-0114). */
private const val RELEASE_APP = "app.mapsloth"
private const val TEST_APP = "app.mapsloth.debug"

private const val RELEASES = "https://api.github.com/repos/codeStev/mapSloth/releases?per_page=100"
private const val TIMEOUT_MILLIS = 20_000
private const val BUFFER = 64 * 1024

/**
 * The APKs on the repository's public releases page (ADR-0115), through
 * GitHub's API without an account. [open] reads an address.
 */
class GitHubBuildSource(private val context: Context, private val open: (String) -> InputStream = ::read) :
    BuildSource {

    override fun list(): List<Build> {
        val json = open(RELEASES).bufferedReader().use { it.readText() }
        return publishedBuilds(json) { fitOver(it, installed(app(it))) }
    }

    override fun download(build: Build, progress: (Float) -> Unit): File {
        // Only the last download is kept.
        val folder = File(context.cacheDir, "builds")
        folder.deleteRecursively()
        if (!folder.mkdirs()) throw IOException("there is no room for it")
        val apk = File(folder, build.file)
        val hash = MessageDigest.getInstance("SHA-256")
        DigestInputStream(open(build.url), hash).use { from ->
            apk.outputStream().use { to -> copy(from, to) { progress((it.toFloat() / build.bytes).coerceAtMost(1f)) } }
        }
        if (hash.digest().joinToString("") { "%02x".format(it) } != build.sha256) {
            apk.delete()
            throw IOException("the file arrived damaged, try again")
        }
        return apk
    }

    override fun install(apk: File) {
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", apk)
        context.startActivity(
            Intent(Intent.ACTION_VIEW)
                .setDataAndType(uri, "application/vnd.android.package-archive")
                .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION),
        )
    }

    private fun app(build: Build) = if (build.test) TEST_APP else RELEASE_APP

    private fun installed(app: String): InstalledApp? = try {
        val info = context.packageManager.getPackageInfo(app, 0)
        val flags = info.applicationInfo?.flags ?: 0
        InstalledApp(
            info.versionName.orEmpty(),
            info.longVersionCode,
            debuggable = flags and ApplicationInfo.FLAG_DEBUGGABLE != 0,
        )
    } catch (_: NameNotFoundException) {
        null
    }
}

/** Copies [from] to [to], telling [done] how many bytes there are. */
private fun copy(from: InputStream, to: OutputStream, done: (Long) -> Unit) {
    val buffer = ByteArray(BUFFER)
    var bytes = 0L
    var count = from.read(buffer)
    while (count >= 0) {
        to.write(buffer, 0, count)
        bytes += count
        done(bytes)
        count = from.read(buffer)
    }
}

/** Reads [address] over HTTPS. */
private fun read(address: String): InputStream {
    val connection = URL(address).openConnection() as HttpURLConnection
    connection.connectTimeout = TIMEOUT_MILLIS
    connection.readTimeout = TIMEOUT_MILLIS
    connection.setRequestProperty("User-Agent", "MapSloth")
    val code = connection.responseCode
    if (code != HttpURLConnection.HTTP_OK) {
        connection.disconnect()
        throw IOException("GitHub answered with $code")
    }
    return connection.inputStream
}
