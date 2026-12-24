package app.mapsloth.platform

import android.content.Context
import android.content.Intent
import android.os.Environment
import android.provider.Settings
import androidx.core.net.toUri

/** Whether the app may read and write the shared folder (ADR-0097). */
fun mayUseFiles(): Boolean = Environment.isExternalStorageManager()

/** All files access lives in the system settings: opens them. */
fun askForFiles(context: Context) {
    context.startActivity(
        Intent(
            Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
            "package:${context.packageName}".toUri(),
        ),
    )
}
