package app.mapsloth.app

import android.graphics.Color
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import app.mapsloth.bridge.Core
import app.mapsloth.bridge.Outputs
import app.mapsloth.bridge.Ports
import app.mapsloth.platform.ContentPackFiles
import app.mapsloth.platform.GitHubBuildSource
import app.mapsloth.platform.KeystoreVault
import app.mapsloth.platform.SmbShareClient
import app.mapsloth.platform.SystemPrinter
import app.mapsloth.platform.SystemRoots
import app.mapsloth.platform.SystemSharer
import app.mapsloth.platform.SystemSoundPlayer
import app.mapsloth.platform.SystemWorkNotice
import app.mapsloth.platform.askForFiles
import app.mapsloth.platform.mayUseFiles
import app.mapsloth.platform.sharedFolder
import app.mapsloth.ui.App
import app.mapsloth.ui.MapSlothTheme
import app.mapsloth.ui.screen.PermissionScreen
import app.mapsloth.ui.themeOf
import uniffi.mapsloth_session.Intent

/** MapSloth's one activity: permission, start screen, map (ADR-0097). */
class MainActivity : ComponentActivity() {
    private var allowed by mutableStateOf(false)
    private var core by mutableStateOf<Core?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            val theme = themeOf(core)
            // The system bars' icons stay readable on the theme.
            LaunchedEffect(theme.light) { enableEdgeToEdge(bars(theme.light), bars(theme.light)) }
            MapSlothTheme(theme) {
                if (!allowed) {
                    PermissionScreen(onAllow = { askForFiles(this) })
                } else {
                    core?.let { App(it) }
                }
            }
        }
    }

    /** See-through system bars with dark icons on a [light] theme. */
    private fun bars(light: Boolean): SystemBarStyle = when {
        light -> SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
        else -> SystemBarStyle.dark(Color.TRANSPARENT)
    }

    /** Wires the session to this device. */
    private fun start(): Core =
        Core(
            filesDir,
            sharedFolder(),
            Ports(
                KeystoreVault(this),
                SystemRoots(),
                ContentPackFiles(this),
                SmbShareClient(),
                Outputs(SystemPrinter(this), SystemSharer(this), SystemSoundPlayer(), SystemWorkNotice(this)),
                GitHubBuildSource(this),
            ),
        )

    override fun onResume() {
        super.onResume()
        allowed = mayUseFiles()
        if (allowed && core == null) core = start()
    }

    override fun onPause() {
        super.onPause()
        core?.send(Intent.AutosaveTick)
        core?.saveSettings()
    }
}
