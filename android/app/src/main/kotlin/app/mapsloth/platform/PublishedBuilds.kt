package app.mapsloth.platform

import app.mapsloth.bridge.Build
import app.mapsloth.bridge.Fit
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException

/** `MapSloth-0.3.0-android-arm64.apk`. */
private val RELEASE = Regex("""MapSloth-(\d+\.\d+\.\d+)-android-arm64\.apk""")

/**
 * `MapSloth-Test-0.2.0-abc1234-android-arm64.apk`, with `map-layers-` before
 * the commit for the branch feature/map-layers (`packaging/publish-test-build.sh`).
 */
private val TEST = Regex("""MapSloth-Test-(\d+\.\d+\.\d+)-(?:([a-z0-9-]+)-)?([0-9a-f]{7})-android-arm64\.apk""")

/** Where the repository's release files are. */
private const val DOWNLOADS = "https://github.com/codeStev/mapSloth/releases/download/"

/** The hash GitHub keeps of each release file. */
private const val SHA256 = "sha256:"

/**
 * The APKs in GitHub's list of releases ([json]), newest first; [fit]
 * says what installing one would do. Files with other names, without a
 * hash or from elsewhere are left out.
 */
fun publishedBuilds(json: String, fit: (Build) -> Fit): List<Build> = try {
    JSONArray(json).objects()
        .flatMap { it.getJSONArray("assets").objects() }
        .mapNotNull(::build)
        .map { it.copy(fit = fit(it)) }
        .sortedByDescending { it.published }
} catch (e: JSONException) {
    throw IOException("GitHub's answer can't be read", e)
}

private fun JSONArray.objects(): List<JSONObject> = List(length(), ::getJSONObject)

private fun build(asset: JSONObject): Build? {
    val file = asset.getString("name")
    val test = TEST.matchEntire(file)
    val named = test ?: RELEASE.matchEntire(file)
    val url = asset.getString("browser_download_url")
    val digest = asset.optString("digest")
    if (named == null || !url.startsWith(DOWNLOADS) || !digest.startsWith(SHA256)) return null
    return Build(
        file = file,
        test = test != null,
        version = named.groupValues[1],
        branch = test?.groupValues?.get(2)?.ifEmpty { null },
        commit = test?.groupValues?.last(),
        published = asset.getString("updated_at"),
        bytes = asset.getLong("size"),
        url = url,
        sha256 = digest.removePrefix(SHA256),
        fit = Fit.READY,
    )
}

/** An app on this tablet, as far as installing another build over it goes. */
data class InstalledApp(val versionName: String, val versionCode: Long, val debuggable: Boolean)

/** What installing [build] over [installed] would do (`null`: that app isn't there). */
fun fitOver(build: Build, installed: InstalledApp?): Fit = when {
    installed == null -> Fit.READY
    // Before ADR-0114 test builds had the release's app id, but their own key.
    !build.test && installed.debuggable -> Fit.OTHER_KEY
    versionCode(build.version) < installed.versionCode -> Fit.OLDER
    installed.versionName == versionName(build) -> Fit.INSTALLED
    else -> Fit.READY
}

/** The version name Gradle gave it (`app/build.gradle.kts`). */
private fun versionName(build: Build): String =
    if (build.test) "${build.version}-test+${build.commit}" else build.version

/** Two digits for each part of a version. */
private const val PART = 100

/** Gradle's version code: 0.2.0 is 200, 1.0.0 is 10000. */
private fun versionCode(version: String): Long =
    version.split(".").fold(0L) { code, part -> code * PART + part.toLong() }
