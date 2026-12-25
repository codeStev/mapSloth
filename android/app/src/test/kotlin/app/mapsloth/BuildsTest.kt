package app.mapsloth

import android.app.Activity
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.junit4.v2.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import app.mapsloth.bridge.Build
import app.mapsloth.bridge.BuildSource
import app.mapsloth.bridge.Builds
import app.mapsloth.bridge.Fit
import app.mapsloth.platform.GitHubBuildSource
import app.mapsloth.platform.InstalledApp
import app.mapsloth.platform.fitOver
import app.mapsloth.platform.publishedBuilds
import app.mapsloth.ui.App
import app.mapsloth.ui.BuildsDialog
import app.mapsloth.ui.MapSlothTheme
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File
import java.io.IOException
import java.security.MessageDigest

private const val DOWNLOADS = "https://github.com/codeStev/mapSloth/releases/download"
private const val TEST_BUILD = "MapSloth-Test-0.2.0-abc1234-android-arm64.apk"

/** Listing, checking and installing other builds (ADR-0115). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [36], qualifiers = "w1280dp-h800dp-land-mdpi")
class BuildsTest {
    @get:Rule val compose = createComposeRule()

    @get:Rule val tmp = TemporaryFolder()

    private val content = ByteArray(200_000) { it.toByte() }
    private val hash = MessageDigest.getInstance("SHA-256").digest(content).joinToString("") { "%02x".format(it) }

    private fun asset(name: String, day: Int, base: String = DOWNLOADS, digest: String = "\"sha256:$hash\"") =
        """{"name": "$name", "updated_at": "2026-12-0${day}T10:00:00Z", "size": ${content.size},
            "digest": $digest, "browser_download_url": "$base/x/$name"}"""

    private fun releases(vararg assets: String) = """[{"assets": []}, {"assets": [${assets.joinToString()}]}]"""

    private fun build(version: String, commit: String? = null, fit: Fit = Fit.READY, branch: String? = null) = Build(
        file = "$version-$commit.apk",
        test = commit != null,
        version = version,
        branch = branch,
        commit = commit,
        published = "2026-12-01T10:00:00Z",
        bytes = 1,
        url = "",
        sha256 = "",
        fit = fit,
    )

    @Test
    fun theListHoldsOnlyTheAppsOwnApks() {
        val json = releases(
            asset(TEST_BUILD, 1),
            asset("MapSloth-0.3.0-android-arm64.apk", 2),
            asset("MapSloth-0.3.0-x86_64.AppImage", 3),
            asset("MapSloth-0.4.0-android-arm64.apk", 4, base = "https://example.com"),
            asset("MapSloth-0.5.0-android-arm64.apk", 5, digest = "null"),
        )
        val found = publishedBuilds(json) { Fit.READY }
        assertEquals(listOf("0.3.0" to null, "0.2.0" to "abc1234"), found.map { it.version to it.commit })
        assertEquals(listOf(false, true), found.map { it.test })
        assertThrows(IOException::class.java) { publishedBuilds("<html>") { Fit.READY } }
    }

    @Test
    fun aBranchsBuildSaysWhichBranch() {
        val json = releases(
            asset("MapSloth-Test-0.2.0-map-layers-2-def5678-android-arm64.apk", 2),
            asset(TEST_BUILD, 1),
        )
        val found = publishedBuilds(json) { Fit.READY }
        assertEquals(listOf("map-layers-2" to "def5678", null to "abc1234"), found.map { it.branch to it.commit })
        assertTrue(found.all { it.test })
    }

    @Test
    fun whatAndroidWouldRefuseIsKnownBefore() {
        val release = InstalledApp("0.3.0", 300, debuggable = false)
        assertEquals(Fit.READY, fitOver(build("0.3.0"), null))
        assertEquals(Fit.INSTALLED, fitOver(build("0.3.0"), release))
        assertEquals(Fit.READY, fitOver(build("0.3.1"), release))
        assertEquals(Fit.OLDER, fitOver(build("0.2.0"), release))
        assertEquals(Fit.OTHER_KEY, fitOver(build("0.3.0"), release.copy(debuggable = true)))
        val test = InstalledApp("0.3.0-test+abc1234", 300, debuggable = true)
        assertEquals(Fit.INSTALLED, fitOver(build("0.3.0", "abc1234"), test))
        assertEquals(Fit.READY, fitOver(build("0.3.0", "def5678"), test))
    }

    @Test
    fun aDownloadIsChecked() {
        val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
        var sent = content
        val source = GitHubBuildSource(activity) { address ->
            if (address.startsWith(DOWNLOADS)) sent.inputStream() else releases(asset(TEST_BUILD, 1)).byteInputStream()
        }
        val build = source.list().single()
        var progress = 0f
        val apk = source.download(build) { progress = it }
        assertEquals(1f, progress)
        assertTrue(apk.readBytes().contentEquals(content))

        sent = content.copyOf(100)
        assertThrows("cut off", IOException::class.java) { source.download(build) {} }
        assertFalse(apk.exists())
    }

    @Test
    fun versionsOnTheStartScreenListsEachKindAndInstallsABuild() {
        val installed = mutableListOf<File>()
        val source = object : BuildSource {
            override fun list() = listOf(
                build("0.3.0"),
                build("0.2.0", "abc1234", Fit.INSTALLED, branch = "map-layers"),
                build("0.2.0", "def5678"),
                build("0.1.0", fit = Fit.OLDER),
            )

            override fun download(build: Build, progress: (Float) -> Unit) = File(build.file)

            override fun install(apk: File) {
                installed += apk
            }
        }
        val core = testCore(tmp.newFolder("files"), tmp.newFolder("maps"), builds = source)
        compose.setContent { MapSlothTheme { App(core) } }
        compose.onNodeWithTag("versions").performClick()
        compose.waitUntil { core.builds.found != null }
        compose.onNodeWithTag("install-0.2.0-abc1234.apk").assertIsNotEnabled()
        compose.onNodeWithText("map-layers (abc1234)").assertExists()
        compose.onNodeWithTag("install-0.2.0-def5678.apk").assertDoesNotExist()
        compose.onNodeWithTag("builds-develop").performClick()
        compose.onNodeWithTag("install-0.2.0-def5678.apk").assertIsEnabled()
        compose.onNodeWithTag("install-0.2.0-abc1234.apk").assertDoesNotExist()
        compose.onNodeWithTag("builds-release").performClick()
        compose.onNodeWithTag("install-0.1.0-null.apk").assertIsNotEnabled()
        compose.onNodeWithText("Older than the installed version.", substring = true).assertExists()
        compose.onNodeWithTag("install-0.3.0-null.apk").assertIsEnabled().performClick()
        compose.waitUntil { installed.isNotEmpty() }
        assertEquals("0.3.0-null.apk", installed.single().name)
        compose.onNodeWithTag("close-builds").performClick()
        compose.onNodeWithTag("builds").assertDoesNotExist()
    }

    @Test
    @Config(qualifiers = "w780dp-h318dp-land-mdpi")
    fun aPhoneShowsSeveralVersionsAndSaysWhyThereAreNone() {
        val source = object : BuildSource by NoBuilds {
            override fun list() = listOf("aaaaaaa", "bbbbbbb", "ccccccc").map { build("0.2.0", it) }
        }
        val builds = Builds(source)
        compose.setContent { MapSlothTheme { BuildsDialog(builds) {} } }
        compose.waitUntil { builds.found != null }
        for (commit in listOf("aaaaaaa", "bbbbbbb", "ccccccc")) {
            compose.onNodeWithTag("install-0.2.0-$commit.apk").assertIsDisplayed()
        }
        compose.onNodeWithTag("builds-pull_request").performClick()
        compose.onNodeWithTag("builds-note").assertTextContains("No feature is being tried out", substring = true)
    }
}
