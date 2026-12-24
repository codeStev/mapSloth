package app.mapsloth.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.mapsloth.bridge.Core
import app.mapsloth.platform.KeystoreVault
import app.mapsloth.platform.SystemPrinter
import app.mapsloth.platform.SystemRoots
import app.mapsloth.platform.SystemSharer
import app.mapsloth.platform.askForFiles
import app.mapsloth.platform.mayUseFiles
import app.mapsloth.platform.sharedFolder
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.screen.PermissionScreen
import uniffi.mapsloth_session.Intent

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
                    PermissionScreen(onAllow = { askForFiles(this) })
                } else {
                    App(core ?: start())
                }
            }
        }
    }

    /** Wires the session to this device. */
    private fun start(): Core =
        Core(
            filesDir,
            sharedFolder(),
            KeystoreVault(this),
            SystemRoots(),
            SystemPrinter(this),
            SystemSharer(this),
        ).also { core = it }

    override fun onResume() {
        super.onResume()
        allowed = mayUseFiles()
    }

    override fun onPause() {
        super.onPause()
        core?.send(Intent.AutosaveTick)
        core?.saveSettings()
    }
}
