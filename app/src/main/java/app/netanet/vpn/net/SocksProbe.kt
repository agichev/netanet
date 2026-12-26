package app.netanet.vpn.net

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.InputStream
import java.io.OutputStream
import java.net.InetSocketAddress
import java.net.Socket

data class SocksCheckResult(
    val ok: Boolean,
    val exitIp: String? = null,
    val latencyMs: Long? = null,
    val endpoint: String? = null,
    val error: String? = null
)

/**
 * Verifies real end-to-end traffic through Tor's local SOCKS5 port using ATYP=DOMAIN (0x03),
 * proving BOTH remote DNS resolution over Tor AND working TCP exit connectivity.
 */
object SocksProbe {

    private val ipRegex = Regex("\"IP\"\\s*:\\s*\"([^\"]+)\"")

    suspend fun verify(socksPort: Int, timeoutMs: Int = 12_000): SocksCheckResult =
        withContext(Dispatchers.IO) {
            if (socksPort <= 0) {
                return@withContext SocksCheckResult(ok = false, error = "SOCKS5 port unavailable")
            }

            // Try Tor Check API first (returns real Exit IP), then Cloudflare 204 fallback
            val primary = probeDomainHttp(
                socksPort = socksPort,
                host = "check.torproject.org",
                port = 80,
                path = "/api/ip",
                timeoutMs = timeoutMs
            )
            if (primary.ok) {
                return@withContext primary
            }

            val fallback = probeDomainHttp(
                socksPort = socksPort,
                host = "cp.cloudflare.com",
                port = 80,
                path = "/generate_204",
                timeoutMs = timeoutMs
            )
            if (fallback.ok) {
                return@withContext fallback
            }

            SocksCheckResult(
                ok = false,
                error = primary.error ?: fallback.error ?: "No response over SOCKS5"
            )
        }

    private fun probeDomainHttp(
        socksPort: Int,
        host: String,
        port: Int,
        path: String,
        timeoutMs: Int
    ): SocksCheckResult {
        val socket = Socket()
        val start = System.nanoTime()
        return try {
            socket.soTimeout = timeoutMs
            socket.connect(InetSocketAddress("127.0.0.1", socksPort), 4000)

            val out = socket.getOutputStream()
            val inp = socket.getInputStream()

            // 1. SOCKS5 Greeting: VER=5, NMETHODS=1, METHOD=0 (NO AUTH)
            out.write(byteArrayOf(0x05, 0x01, 0x00))
            out.flush()
            val greeting = readExact(inp, 2)
            if (greeting[0].toInt() != 0x05 || greeting[1].toInt() != 0x00) {
                return SocksCheckResult(ok = false, error = "SOCKS5 auth rejected")
            }

            // 2. SOCKS5 CONNECT with ATYP=DOMAIN (0x03) so Tor resolves DNS remotely
            val hostBytes = host.toByteArray(Charsets.US_ASCII)
            val req = ByteArray(4 + 1 + hostBytes.size + 2)
            req[0] = 0x05 // VER
            req[1] = 0x01 // CMD = CONNECT
            req[2] = 0x00 // RSV
            req[3] = 0x03 // ATYP = DOMAINNAME
            req[4] = hostBytes.size.toByte()
            System.arraycopy(hostBytes, 0, req, 5, hostBytes.size)
            val pIdx = 5 + hostBytes.size
            req[pIdx] = ((port shr 8) and 0xFF).toByte()
            req[pIdx + 1] = (port and 0xFF).toByte()
            out.write(req)
            out.flush()

            // 3. SOCKS5 Reply
            val repHdr = readExact(inp, 4)
            val repCode = repHdr[1].toInt() and 0xFF
            if (repCode != 0x00) {
                return SocksCheckResult(
                    ok = false,
                    error = "SOCKS5 error 0x${repCode.toString(16)}"
                )
            }
            // Drain bound address
            when (repHdr[3].toInt() and 0xFF) {
                0x01 -> readExact(inp, 4 + 2) // IPv4
                0x03 -> {
                    val len = readExact(inp, 1)[0].toInt() and 0xFF
                    readExact(inp, len + 2)
                }
                0x04 -> readExact(inp, 16 + 2) // IPv6
                else -> return SocksCheckResult(ok = false, error = "SOCKS5 unknown ATYP")
            }

            // 4. Send minimal HTTP/1.1 GET request
            val httpReq = "GET $path HTTP/1.1\r\nHost: $host\r\nUser-Agent: Netanet/1.0\r\nConnection: close\r\n\r\n"
            out.write(httpReq.toByteArray(Charsets.US_ASCII))
            out.flush()

            val response = readResponsePrefix(inp, maxBytes = 2048)
            val elapsedMs = ((System.nanoTime() - start) / 1_000_000L).coerceAtLeast(1L)

            if (response.startsWith("HTTP/1.")) {
                val exitIp = ipRegex.find(response)?.groupValues?.getOrNull(1)
                SocksCheckResult(
                    ok = true,
                    exitIp = exitIp,
                    latencyMs = elapsedMs,
                    endpoint = host
                )
            } else {
                SocksCheckResult(ok = false, error = "Empty HTTP response from $host")
            }
        } catch (e: Exception) {
            SocksCheckResult(
                ok = false,
                error = "${e.javaClass.simpleName}: ${e.message?.take(48) ?: "timeout"}"
            )
        } finally {
            try {
                socket.close()
            } catch (_: Exception) {
            }
        }
    }

    private fun readExact(inp: InputStream, count: Int): ByteArray {
        val buf = ByteArray(count)
        var offset = 0
        while (offset < count) {
            val read = inp.read(buf, offset, count - offset)
            if (read < 0) throw IllegalStateException("Unexpected EOF from SOCKS5")
            offset += read
        }
        return buf
    }

    private fun readResponsePrefix(inp: InputStream, maxBytes: Int): String {
        val buf = ByteArray(maxBytes)
        var total = 0
        while (total < maxBytes) {
            val read = inp.read(buf, total, maxBytes - total)
            if (read < 0) break
            total += read
            // Stop early if we already received headers and IP JSON or 204 status
            if (total > 120) {
                val text = String(buf, 0, total, Charsets.UTF_8)
                if (text.contains("\"IP\"") || text.contains("204 No Content")) {
                    return text
                }
            }
        }
        return String(buf, 0, total, Charsets.UTF_8)
    }
}
