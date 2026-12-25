package app.mapsloth.bridge

import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject
import java.security.GeneralSecurityException

/** The secret all servers are kept in, with their logins. */
private const val SECRET = "network-shares"

/** The servers with network shares and their logins, kept in [vault] (ADR-0117). */
internal class ServerLogins(private val vault: Vault) {
    fun keep(servers: List<KnownServer>) {
        val entries = servers.map {
            JSONObject(
                mapOf(
                    "server" to it.server.host,
                    "user" to it.server.user,
                    "password" to it.server.password,
                    "places" to JSONArray(it.places),
                ),
            )
        }
        vault.set(SECRET, JSONArray(entries).toString())
    }

    /** The servers in the vault; none if it can't be opened (a restored backup lacks the key). */
    fun kept(): List<KnownServer> = try {
        val entries = JSONArray(vault.get(SECRET) ?: "[]")
        merged((0 until entries.length()).map { known(entries.getJSONObject(it)) })
    } catch (_: GeneralSecurityException) {
        emptyList()
    } catch (_: JSONException) {
        emptyList()
    }

    private fun known(entry: JSONObject): KnownServer {
        val user = entry.getString("user")
        val password = entry.getString("password")
        // Test builds before ADR-0129 kept one address per folder.
        val old = entry.optString("address").removePrefix(SMB)
        if (old.isNotEmpty()) {
            return KnownServer(Server(old.substringBefore('/'), user, password), listOf(old.substringAfter('/')))
        }
        val places = entry.getJSONArray("places")
        return KnownServer(
            Server(entry.getString("server"), user, password),
            (0 until places.length()).map(places::getString),
        )
    }

    /** One entry per server, with the login used last. */
    private fun merged(all: List<KnownServer>): List<KnownServer> = all.groupBy { it.server.host }.values.map { same ->
        KnownServer(same.last().server, same.flatMap { it.places }.distinct())
    }
}
