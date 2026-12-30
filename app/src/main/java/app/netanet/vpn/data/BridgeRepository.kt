package app.netanet.vpn.data

import android.content.Context
import app.netanet.vpn.model.Bridge
import app.netanet.vpn.model.BridgeListsMeta
import app.netanet.vpn.model.BridgeSource
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder

data class BridgeLoadResult(
    val bridges: List<Bridge>,
    val meta: BridgeListsMeta,
    val warnings: List<String>
)

private data class MirrorEndpoint(
    val label: String,
    val url: String
)

class BridgeRepository(
    private val context: Context,
    private val settings: AppSettings
) {
    private val cacheDir = File(context.filesDir, "bridge_cache").apply { mkdirs() }
    private val webTunnelCache = File(cacheDir, "webtunnel.txt")
    private val webTunnelBackupCache = File(cacheDir, "webtunnel_backup.txt")
    private val top100Cache = File(cacheDir, "top100.txt")
    private val metaPrefs = context.getSharedPreferences("bridge_cache_meta", Context.MODE_PRIVATE)

    suspend fun loadCached(): BridgeLoadResult = withContext(Dispatchers.IO) {
        val wtText = if (webTunnelCache.exists()) webTunnelCache.readText() else ""
        val wtBackupText = if (webTunnelBackupCache.exists()) webTunnelBackupCache.readText() else ""
        val topText = if (top100Cache.exists()) top100Cache.readText() else ""

        val wtBridges = BridgeParser.parseList(wtText, BridgeSource.WEBTUNNEL_LIST, 0)
        val wtBackupBridges = BridgeParser.parseList(wtBackupText, BridgeSource.WEBTUNNEL_BACKUP, wtBridges.size)
        val topBridges = BridgeParser.parseList(topText, BridgeSource.TOP100_LIST, wtBridges.size + wtBackupBridges.size)
        val ts = metaPrefs.getLong(KEY_LAST_UPDATED, 0L).takeIf { it > 0L }

        BridgeLoadResult(
            bridges = wtBridges + wtBackupBridges + topBridges,
            meta = BridgeListsMeta(
                webTunnelCount = wtBridges.size,
                webTunnelBackupCount = wtBackupBridges.size,
                top100Count = topBridges.size,
                lastUpdatedEpochMs = ts,
                usedCache = true
            ),
            warnings = emptyList()
        )
    }

    suspend fun fetchLatest(onLog: (String) -> Unit): BridgeLoadResult = withContext(Dispatchers.IO) {
        val warnings = mutableListOf<String>()
        var usedCache = false
        val lang = settings.languageCode.lowercase()

        val wtCandidates = buildMirrors(
            userUrl = settings.webTunnelUrl,
            githubPath = "igareck/vpn-configs-for-russia/main/TOR-BRIDGES/TOR_BRIDGES_WEBTUNNEL.txt",
            jsdelivrPath = "igareck/vpn-configs-for-russia@main/TOR-BRIDGES/TOR_BRIDGES_WEBTUNNEL.txt",
            langCode = lang
        )
        val wtBackupCandidates = buildMirrors(
            userUrl = BACKUP_WEBTUNNEL_URL,
            githubPath = "scriptzteam/Tor-Bridges-Collector-v2/main/bridges/webtunnel_tested.txt",
            jsdelivrPath = "scriptzteam/Tor-Bridges-Collector-v2@main/bridges/webtunnel_tested.txt",
            langCode = lang
        )
        val topCandidates = buildMirrors(
            userUrl = settings.top100Url,
            githubPath = "igareck/vpn-configs-for-russia/main/TOR-BRIDGES/TOR_BRIDGES_TOP100.txt",
            jsdelivrPath = "igareck/vpn-configs-for-russia@main/TOR-BRIDGES/TOR_BRIDGES_TOP100.txt",
            langCode = lang
        )

        onLog("Fetching primary WebTunnel list...")
        val wtParsed = fetchFirstWorkingParsed(wtCandidates, BridgeSource.WEBTUNNEL_LIST, 0, onLog)
        val wtBridges = if (wtParsed != null && wtParsed.isNotEmpty()) {
            webTunnelCache.writeText(wtParsed.joinToString("\n") { it.rawLine })
            wtParsed
        } else {
            usedCache = true
            warnings.add("Primary WebTunnel fetch failed, using cached list")
            val cachedText = if (webTunnelCache.exists()) webTunnelCache.readText() else ""
            BridgeParser.parseList(cachedText, BridgeSource.WEBTUNNEL_LIST, 0)
        }

        onLog("Fetching Top 100 list...")
        val topParsed = fetchFirstWorkingParsed(topCandidates, BridgeSource.TOP100_LIST, wtBridges.size, onLog)
        val topBridges = if (topParsed != null && topParsed.isNotEmpty()) {
            top100Cache.writeText(topParsed.joinToString("\n") { it.rawLine })
            topParsed
        } else {
            usedCache = true
            warnings.add("Top 100 fetch failed, using cached list")
            val cachedText = if (top100Cache.exists()) top100Cache.readText() else ""
            BridgeParser.parseList(cachedText, BridgeSource.TOP100_LIST, wtBridges.size)
        }

        onLog("Fetching backup WebTunnel mirror...")
        val backupOffset = wtBridges.size + topBridges.size
        val wtBackupParsed = fetchFirstWorkingParsed(wtBackupCandidates, BridgeSource.WEBTUNNEL_BACKUP, backupOffset, onLog)
        val wtBackupBridges = if (wtBackupParsed != null && wtBackupParsed.isNotEmpty()) {
            webTunnelBackupCache.writeText(wtBackupParsed.joinToString("\n") { it.rawLine })
            wtBackupParsed
        } else {
            usedCache = true
            warnings.add("Backup WebTunnel fetch failed, using cached list")
            val cachedText = if (webTunnelBackupCache.exists()) webTunnelBackupCache.readText() else ""
            BridgeParser.parseList(cachedText, BridgeSource.WEBTUNNEL_BACKUP, backupOffset)
        }

        val now = System.currentTimeMillis()
        if (wtParsed != null || topParsed != null || wtBackupParsed != null) {
            metaPrefs.edit().putLong(KEY_LAST_UPDATED, now).apply()
        }
        val lastUpdated = if (wtParsed != null || topParsed != null || wtBackupParsed != null) {
            now
        } else {
            metaPrefs.getLong(KEY_LAST_UPDATED, 0L).takeIf { it > 0L }
        }

        onLog("Loaded bridges: wt=${wtBridges.size}, top100=${topBridges.size}, backup_wt=${wtBackupBridges.size}")

        BridgeLoadResult(
            bridges = wtBridges + wtBackupBridges + topBridges,
            meta = BridgeListsMeta(
                webTunnelCount = wtBridges.size,
                webTunnelBackupCount = wtBackupBridges.size,
                top100Count = topBridges.size,
                lastUpdatedEpochMs = lastUpdated,
                usedCache = usedCache
            ),
            warnings = warnings
        )
    }

    private fun buildMirrors(
        userUrl: String,
        githubPath: String,
        jsdelivrPath: String,
        langCode: String
    ): List<MirrorEndpoint> {
        val rawGitHub = "https://raw.githubusercontent.com/$githubPath"
        val rawGithack = "https://raw.githack.com/$githubPath"
        val jsdelivr = "https://cdn.jsdelivr.net/gh/$jsdelivrPath"

        val primaryRaw = convertGitHubBlobToRaw(userUrl.trim()).ifBlank { rawGitHub }
        val encodedTarget = URLEncoder.encode(rawGitHub, "UTF-8")

        val yandexRu = MirrorEndpoint(
            label = "translate.yandex.ru",
            url = "https://translate.yandex.ru/translate?url=$encodedTarget&lang=de-de"
        )
        val yandexCom = MirrorEndpoint(
            label = "translate.yandex.com",
            url = "https://translate.yandex.com/translate?url=$encodedTarget&lang=de-de"
        )
        val googleGoog = MirrorEndpoint(
            label = "translate.goog",
            url = "https://raw-githubusercontent-com.translate.goog/$githubPath?_x_tr_sl=auto&_x_tr_tl=en&_x_tr_hl=en"
        )
        val googleWeb = MirrorEndpoint(
            label = "translate.google.com",
            url = "https://translate.google.com/translate?sl=auto&tl=en&u=$encodedTarget"
        )

        val directRaw = MirrorEndpoint("raw.githubusercontent.com", primaryRaw)
        val directGithack = MirrorEndpoint("raw.githack.com", rawGithack)
        val cdnJsdelivr = MirrorEndpoint("cdn.jsdelivr.net", jsdelivr)

        val ordered = when (langCode) {
            "ru", "be" -> listOf(
                directGithack, directRaw, yandexRu, yandexCom, cdnJsdelivr, googleGoog, googleWeb
            )
            "zh" -> listOf(
                cdnJsdelivr, directGithack, directRaw, yandexCom, yandexRu, googleGoog, googleWeb
            )
            else -> listOf(
                directGithack, directRaw, cdnJsdelivr, googleGoog, googleWeb, yandexCom, yandexRu
            )
        }

        val seen = HashSet<String>()
        return ordered.filter { seen.add(it.url) }
    }

    private fun convertGitHubBlobToRaw(url: String): String {
        val match = GITHUB_BLOB_REGEX.matchEntire(url) ?: return url
        val (owner, repo, branch, path) = match.destructured
        return "https://raw.githubusercontent.com/$owner/$repo/$branch/$path"
    }

    private fun fetchFirstWorkingParsed(
        mirrors: List<MirrorEndpoint>,
        source: BridgeSource,
        startOrderIndex: Int,
        onLog: (String) -> Unit
    ): List<Bridge>? {
        for (mirror in mirrors) {
            try {
                val body = httpGet(mirror.url)
                if (!body.isNullOrBlank()) {
                    val parsed = BridgeParser.parseList(body, source, startOrderIndex)
                    if (parsed.isNotEmpty()) {
                        onLog("Fetched ${parsed.size} entries via ${mirror.label}")
                        return parsed
                    } else {
                        onLog("No valid entries from ${mirror.label}, trying next mirror...")
                    }
                }
            } catch (e: Exception) {
                onLog("Mirror failed (${mirror.label}): ${e.javaClass.simpleName}")
            }
        }
        return null
    }

    private fun httpGet(urlString: String): String? {
        var currentUrl = urlString
        var redirects = 0
        while (redirects <= MAX_REDIRECTS) {
            val parsed = URL(currentUrl)
            if (!parsed.protocol.equals("https", ignoreCase = true)) {
                throw SecurityException("Non-HTTPS URL blocked")
            }
            if (BridgeParser.isPrivateOrLoopbackHost(parsed.host)) {
                throw SecurityException("Private/loopback host blocked")
            }

            var conn: HttpURLConnection? = null
            try {
                conn = (parsed.openConnection() as HttpURLConnection).apply {
                    connectTimeout = 9000
                    readTimeout = 13000
                    instanceFollowRedirects = false
                    requestMethod = "GET"
                    setRequestProperty(
                        "User-Agent",
                        "Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Mobile Safari/537.36"
                    )
                    setRequestProperty("Accept", "text/html,text/plain,*/*")
                    setRequestProperty("Cache-Control", "no-cache")
                }
                val code = conn.responseCode
                if (code in 300..399) {
                    val loc = conn.getHeaderField("Location") ?: throw IllegalStateException("Redirect without Location")
                    currentUrl = URL(parsed, loc).toString()
                    redirects++
                    continue
                }
                if (code in 200..299) {
                    return readBoundedUtf8(conn.inputStream, MAX_RESPONSE_BYTES)
                }
                throw IllegalStateException("HTTP $code")
            } finally {
                conn?.disconnect()
            }
        }
        throw IllegalStateException("Too many redirects")
    }

    private fun readBoundedUtf8(stream: java.io.InputStream, maxBytes: Int): String {
        val out = java.io.ByteArrayOutputStream()
        val buf = ByteArray(8192)
        var total = 0
        stream.use { inp ->
            while (total < maxBytes) {
                val read = inp.read(buf, 0, minOf(buf.size, maxBytes - total))
                if (read < 0) break
                out.write(buf, 0, read)
                total += read
            }
        }
        return out.toString(Charsets.UTF_8.name())
    }

    companion object {
        private const val KEY_LAST_UPDATED = "last_updated_epoch_ms"
        private const val MAX_REDIRECTS = 5
        private const val MAX_RESPONSE_BYTES = 512 * 1024
        const val BACKUP_WEBTUNNEL_URL =
            "https://raw.githubusercontent.com/scriptzteam/Tor-Bridges-Collector-v2/refs/heads/main/bridges/webtunnel_tested.txt"
        private val GITHUB_BLOB_REGEX =
            Regex("^https://github\\.com/([^/]+)/([^/]+)/blob/([^/]+)/(.+)$")
    }
}
