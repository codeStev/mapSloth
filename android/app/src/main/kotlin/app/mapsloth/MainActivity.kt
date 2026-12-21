package app.mapsloth

import android.net.Uri
import android.os.Bundle
import android.os.Environment
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** MapSloth's one activity: permission, start screen, map (ADR-0097). */
class MainActivity : ComponentActivity() {
    private var allowed by mutableStateOf(false)
    private var core: Core? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            MapSlothTheme {
                if (!allowed) {
                    PermissionScreen(onAllow = ::askForFiles)
                } else {
                    App(core ?: Core(applicationContext).also { core = it })
                }
            }
        }
    }

    override fun onResume() {
        super.onResume()
        allowed = Environment.isExternalStorageManager()
    }

    override fun onPause() {
        super.onPause()
        core?.send(uniffi.mapsloth_session.Intent.AutosaveTick)
        core?.session?.saveSettings()
    }

    /** All files access lives in the system settings. */
    private fun askForFiles() {
        startActivity(
            android.content.Intent(
                Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                Uri.parse("package:$packageName"),
            ),
        )
    }
}
