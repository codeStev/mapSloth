package app.mapsloth

import app.mapsloth.bridge.Build
import app.mapsloth.bridge.BuildSource
import java.io.File
import java.io.IOException

/** No network: there are no builds to be had. */
object NoBuilds : BuildSource {
    override fun list(): List<Build> = emptyList()

    override fun download(build: Build, progress: (Float) -> Unit): File = throw IOException("no network")

    override fun install(apk: File) = Unit
}
