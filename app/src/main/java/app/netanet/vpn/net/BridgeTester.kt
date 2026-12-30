package app.netanet.vpn.net

import app.netanet.vpn.data.BridgeParser
import app.netanet.vpn.model.Bridge
import app.netanet.vpn.model.BridgeType
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import java.net.InetSocketAddress
import java.net.Socket
import javax.net.ssl.SNIHostName
import javax.net.ssl.SSLParameters
import javax.net.ssl.SSLSocket
import javax.net.ssl.SSLSocketFactory

data class ProbeResult(
    val bridgeId: String,
    val reachable: Boolean,
    val latencyMs: Long?,
    val error: String? = null
)

object BridgeTester {

    suspend fun probeBridge(bridge: Bridge, timeoutMs: Int): ProbeResult = withContext(Dispatchers.IO) {
        if (BridgeParser.isPrivateOrLoopbackHost(bridge.probeHost)) {
            return@withContext ProbeResult(bridge.id, reachable = false, latencyMs = null, error = "blocked host")
        }
        when (bridge.type) {
            BridgeType.WEBTUNNEL -> probeWebTunnel(bridge, timeoutMs)
            BridgeType.MEEK_LITE, BridgeType.SNOWFLAKE -> {
                ProbeResult(bridge.id, reachable = true, latencyMs = null, error = null)
            }
            BridgeType.OBFS4, BridgeType.VANILLA -> probeTcp(bridge, timeoutMs)
        }
    }

    private fun probeTcp(bridge: Bridge, timeoutMs: Int): ProbeResult {
        val socket = Socket()
        val start = System.nanoTime()
        return try {
            socket.soTimeout = timeoutMs
            socket.connect(InetSocketAddress(bridge.probeHost, bridge.probePort), timeoutMs)
            val elapsedMs = ((System.nanoTime() - start) / 1_000_000L).coerceAtLeast(1L)
            ProbeResult(bridge.id, reachable = true, latencyMs = elapsedMs)
        } catch (e: Exception) {
            ProbeResult(
                bridgeId = bridge.id,
                reachable = false,
                latencyMs = null,
                error = conciseError(e)
            )
        } finally {
            try {
                socket.close()
            } catch (_: Exception) {
            }
        }
    }

    /**
     * Real TCP + TLS handshake probe with SNI set to the WebTunnel URL hostname.
     * WebTunnel servers deliberately return 404/403/400 on non-WebSocket HTTP requests,
     * so completing TCP+TLS handshake proves the endpoint is reachable past DPI/SNI filtering.
     */
    private fun probeWebTunnel(bridge: Bridge, timeoutMs: Int): ProbeResult {
        val rawSocket = Socket()
        var sslSocket: SSLSocket? = null
        val start = System.nanoTime()
        return try {
            rawSocket.soTimeout = timeoutMs
            rawSocket.connect(InetSocketAddress(bridge.probeHost, bridge.probePort), timeoutMs)

            val factory = SSLSocketFactory.getDefault() as SSLSocketFactory
            sslSocket = factory.createSocket(
                rawSocket,
                bridge.probeHost,
                bridge.probePort,
                true
            ) as SSLSocket

            val params = SSLParameters().apply {
                if (bridge.probeHost.any { it.isLetter() }) {
                    serverNames = listOf(SNIHostName(bridge.probeHost))
                }
            }
            sslSocket.sslParameters = params
            sslSocket.soTimeout = timeoutMs
            sslSocket.startHandshake()

            val elapsedMs = ((System.nanoTime() - start) / 1_000_000L).coerceAtLeast(1L)
            ProbeResult(bridge.id, reachable = true, latencyMs = elapsedMs)
        } catch (e: Exception) {
            ProbeResult(
                bridgeId = bridge.id,
                reachable = false,
                latencyMs = null,
                error = conciseError(e)
            )
        } finally {
            try {
                sslSocket?.close()
            } catch (_: Exception) {
            }
            try {
                rawSocket.close()
            } catch (_: Exception) {
            }
        }
    }

    suspend fun probeAllSequentialPriority(
        bridges: List<Bridge>,
        timeoutMs: Int,
        concurrency: Int = 8,
        onBridgeStarted: (Bridge) -> Unit,
        onBridgeFinished: (Bridge, ProbeResult) -> Unit
    ): List<ProbeResult> = coroutineScope {
        val semaphore = Semaphore(concurrency)
        val jobs = bridges.map { bridge ->
            async(Dispatchers.IO) {
                semaphore.withPermit {
                    onBridgeStarted(bridge)
                    val res = probeBridge(bridge, timeoutMs)
                    onBridgeFinished(bridge, res)
                    res
                }
            }
        }
        jobs.awaitAll()
    }

    private fun conciseError(e: Exception): String {
        val name = e.javaClass.simpleName
        return when {
            name.contains("SocketTimeout") -> "timeout"
            name.contains("ConnectException") -> "refused"
            name.contains("UnknownHost") -> "dns error"
            name.contains("SSL") -> "tls/sni error"
            name.contains("SocketException") -> "reset"
            else -> e.message?.take(36) ?: name
        }
    }
}
