package app.mapsloth.bridge

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/** What installing a build would do. */
enum class Fit {
    /** It can be installed, over an older one or beside the other app. */
    READY,

    /** It is the one that's installed. */
    INSTALLED,

    /** Android refuses it: a newer version is installed. */
    OLDER,

    /** Android refuses it: the installed app was signed with another key. */
    OTHER_KEY,
}

/** What a build was made from. */
enum class BuildKind {
    /** A version tag. */
    RELEASE,

    /** `develop`: what the next release will be. */
    DEVELOP,

    /** A feature branch, which becomes a pull request (ADR-0121). */
    PULL_REQUEST,
}

/** An APK that can be downloaded (ADR-0115). */
data class Build(
    /** Its file, which no other build shares. */
    val file: String,
    /** The app it is: a release or the test app (ADR-0114). */
    val test: Boolean,
    val version: String,
    /** The feature branch a test build was made from (`null`: develop). */
    val branch: String?,
    /** The commit a test build was made from, shortened. */
    val commit: String?,
    /** When it was published, in ISO 8601. */
    val published: String,
    val bytes: Long,
    val url: String,
    /** The file's SHA-256, in hex. */
    val sha256: String,
    val fit: Fit,
) {
    val kind: BuildKind = when {
        !test -> BuildKind.RELEASE
        branch == null -> BuildKind.DEVELOP
        else -> BuildKind.PULL_REQUEST
    }
}

/** Where MapSloth's builds come from, and Android's installer. */
interface BuildSource {
    /** The builds there are, newest first. */
    @Throws(IOException::class)
    fun list(): List<Build>

    /** Downloads [build] and checks it, telling [progress] how much is done (0 to 1). */
    @Throws(IOException::class)
    fun download(build: Build, progress: (Float) -> Unit): File

    /** Hands [apk] to Android, which asks the user. */
    fun install(apk: File)
}

/** The list of builds, and the one being downloaded. */
class Builds(private val source: BuildSource, private val io: CoroutineDispatcher = Dispatchers.IO) {
    /** The builds found (`null`: not looked yet). */
    var found by mutableStateOf<List<Build>?>(null)
        private set

    /** The build being downloaded. */
    var loading by mutableStateOf<Build?>(null)
        private set

    /** How much of it is there, 0 to 1. */
    var progress by mutableStateOf(0f)
        private set

    /** What went wrong last. */
    var problem by mutableStateOf<String?>(null)
        private set

    /** The kind of builds the user looks at (`null`: not chosen yet). */
    private var chosen by mutableStateOf<BuildKind?>(null)

    /** The kind of builds shown: first that of the installed one, else the first there is. */
    val kind: BuildKind
        get() {
            val builds = found.orEmpty()
            return chosen ?: builds.find { it.fit == Fit.INSTALLED }?.kind
                ?: BuildKind.entries.find { kind -> builds.any { it.kind == kind } }
                ?: BuildKind.RELEASE
        }

    /** Shows the builds of [kind]. */
    fun show(kind: BuildKind) {
        chosen = kind
    }

    /** Looks for builds. */
    suspend fun refresh() {
        problem = null
        try {
            found = withContext(io) { source.list() }
        } catch (e: IOException) {
            problem = "Couldn't get the list: ${e.reason()}"
        }
    }

    /** Downloads [build] and opens Android's installer with it. One at a time. */
    suspend fun install(build: Build) {
        if (loading != null) return
        problem = null
        progress = 0f
        loading = build
        try {
            source.install(withContext(io) { source.download(build) { progress = it } })
        } catch (e: IOException) {
            problem = "Couldn't download it: ${e.reason()}"
        } finally {
            loading = null
        }
    }
}
