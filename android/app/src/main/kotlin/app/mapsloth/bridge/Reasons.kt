package app.mapsloth.bridge

import java.io.IOException
import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import javax.net.ssl.SSLException

/** Why a connection failed, in the user's words rather than Java's. */
fun IOException.reason(): String = when (this) {
    is UnknownHostException -> "there is no server with this name, or no connection to the network"
    is SocketTimeoutException -> "it didn't answer in time"
    is NoRouteToHostException -> "there is no way to it from this network"
    is ConnectException -> "nothing answers at this address"
    is SSLException -> "no secure connection could be made"
    else -> message ?: "the connection broke off"
}
