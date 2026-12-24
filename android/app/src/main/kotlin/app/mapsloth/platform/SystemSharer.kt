package app.mapsloth.platform

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import app.mapsloth.bridge.Sharer
import java.io.File

/** Any kind of file. */
private const val ANY = "*/*"

/**
 * Android's share sheet. Other apps read the files through the manifest's
 * `FileProvider`, only those shared and only while they need them.
 */
class SystemSharer(private val context: Context) : Sharer {
    override fun share(files: List<File>) {
        if (files.isEmpty()) return
        val uris = files.map { FileProvider.getUriForFile(context, "${context.packageName}.files", it) }
        context.startActivity(Intent.createChooser(sending(uris, files.map(::mime)), null))
    }

    private fun sending(uris: List<Uri>, types: List<String>): Intent {
        val intent = if (uris.size == 1) {
            Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris.single())
        } else {
            Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        }
        intent.type = types.distinct().singleOrNull() ?: ANY
        intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        // The grant covers what the clip names, every file of it.
        intent.clipData = ClipData.newRawUri(null, uris.first()).apply {
            uris.drop(1).forEach { addItem(ClipData.Item(it)) }
        }
        return intent
    }

    private fun mime(file: File): String =
        MimeTypeMap.getSingleton().getMimeTypeFromExtension(file.extension.lowercase()) ?: ANY
}
