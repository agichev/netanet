package app.netanet.vpn.data

import app.netanet.vpn.model.Bridge
import app.netanet.vpn.model.BridgeSource
import app.netanet.vpn.model.BridgeType
import java.net.URI
import java.security.MessageDigest

object BridgeParser {

    private val FINGERPRINT_REGEX = Regex("^[0-9A-Fa-f]{40}$")
    private val IPV4_REGEX = Regex("^((25[0-5]|2[0-4]\\d|1?\\d?\\d)\\.){3}(25[0-5]|2[0-4]\\d|1?\\d?\\d)$")
    private val IPV6_REGEX = Regex("^[0-9A-Fa-f:]{2,45}$")
    private val HOSTNAME_REGEX = Regex("^[A-Za-z0-9.-]{1,253}$")
    private val SAFE_VER_REGEX = Regex("^[0-9.]{1,16}$")
    private val SAFE_CERT_REGEX = Regex("^[A-Za-z0-9+/=_-]{16,256}$")
    private val SAFE_IAT_REGEX = Regex("^[0-2]$")
    private val SAFE_PARAM_VALUE_REGEX = Regex("^[A-Za-z0-9._~:/?#\\[\\]@!$&'()*+,;=%-]{1,512}$")
    private val CONTROL_CHARS_REGEX = Regex("[\\u0000-\\u0008\\u000B-\\u001F\\u007F]")
    private val FORBIDDEN_TORRC_CHARS = charArrayOf('\r', '\n', '\u0000', '"', '\'', '\\', ';')

    private val URL_PARAM_REGEX = Regex("url=([^\\s]+)")
    private val HTML_SCRIPT_STYLE_REGEX = Regex("(?is)<(script|style)[^>]*>.*?</\\1>")
    private val HTML_BREAK_REGEX = Regex("(?i)<br\\s*/?>|</(p|div|li|tr|pre|h[1-6])>")
    private val HTML_TAG_REGEX = Regex("<[^>]+>")
    private val NUMERIC_DEC_ENTITY = Regex("&#(\\d+);")
    private val NUMERIC_HEX_ENTITY = Regex("&#[xX]([0-9A-Fa-f]+);")

    private val WEBTUNNEL_INLINE_REGEX = Regex(
        "webtunnel\\s+(\\[[0-9A-Fa-f:]+\\]:\\d+|\\d{1,3}(?:\\.\\d{1,3}){3}:\\d+)\\s+([0-9A-Fa-f]{40})\\s+url=[^\\s<>]+(?:\\s+ver=[0-9.]+)?"
    )
    private val OBFS4_INLINE_REGEX = Regex(
        "obfs4\\s+(\\[[0-9A-Fa-f:]+\\]:\\d+|\\d{1,3}(?:\\.\\d{1,3}){3}:\\d+)\\s+([0-9A-Fa-f]{40})\\s+cert=[^\\s<>]+(?:\\s+iat-mode=\\d+)?"
    )
    private val VANILLA_INLINE_REGEX = Regex(
        "(?<!webtunnel )(?<!obfs4 )(?<!\\w)(\\d{1,3}(?:\\.\\d{1,3}){3}:\\d+)\\s+([0-9A-Fa-f]{40})"
    )

    fun extractCleanText(rawBody: String): String {
        val sanitized = CONTROL_CHARS_REGEX.replace(rawBody, "")
        val lower = sanitized.take(1024).lowercase()
        val looksLikeHtml = lower.contains("<!doctype") ||
            lower.contains("<html") ||
            lower.contains("<body") ||
            lower.contains("<pre") ||
            sanitized.contains("<br", ignoreCase = true)

        if (!looksLikeHtml) return sanitized

        var text = HTML_SCRIPT_STYLE_REGEX.replace(sanitized, "\n")
        text = HTML_BREAK_REGEX.replace(text, "\n")
        text = HTML_TAG_REGEX.replace(text, " ")
        text = unescapeHtmlEntities(text)
        text = CONTROL_CHARS_REGEX.replace(text, "")
        text = text.replace(Regex("(?i)\\burl\\s*=\\s*"), "url=")
            .replace(Regex("(?i)\\bver\\s*=\\s*"), "ver=")
            .replace(Regex("(?i)\\bcert\\s*=\\s*"), "cert=")
            .replace(Regex("(?i)\\biat-mode\\s*=\\s*"), "iat-mode=")
        return text
    }

    fun parseList(
        rawText: String,
        source: BridgeSource,
        startOrderIndex: Int = 0
    ): List<Bridge> {
        val cleanText = extractCleanText(rawText)
        val result = mutableListOf<Bridge>()
        val seen = HashSet<String>()
        var idx = startOrderIndex

        cleanText.lineSequence().forEach { originalLine ->
            val trimmed = originalLine.trim()
                .removePrefix("Bridge ")
                .removePrefix("bridge ")
                .trim()
            if (trimmed.isEmpty() || trimmed.startsWith("#") || trimmed.startsWith("//")) {
                return@forEach
            }
            val parsed = parseSingle(trimmed, source, idx)
            if (parsed != null && seen.add(parsed.rawLine)) {
                result.add(parsed)
                idx++
            }
        }

        if (result.isEmpty()) {
            val inlineMatches = sequence {
                WEBTUNNEL_INLINE_REGEX.findAll(cleanText).forEach { yield(it.value.trim()) }
                OBFS4_INLINE_REGEX.findAll(cleanText).forEach { yield(it.value.trim()) }
                VANILLA_INLINE_REGEX.findAll(cleanText).forEach { yield(it.value.trim()) }
            }
            inlineMatches.forEach { candidate ->
                val parsed = parseSingle(candidate, source, idx)
                if (parsed != null && seen.add(parsed.rawLine)) {
                    result.add(parsed)
                    idx++
                }
            }
        }

        return result
    }

    private fun parseSingle(line: String, source: BridgeSource, orderIndex: Int): Bridge? {
        if (line.length > 1024 || line.any { it in FORBIDDEN_TORRC_CHARS }) return null

        val tokens = line.split(Regex("\\s+")).filter { it.isNotBlank() }
        if (tokens.size < 2) return null

        val firstLower = tokens[0].lowercase()
        val type: BridgeType
        val endpointToken: String
        val fingerprintToken: String
        val paramStartIndex: Int

        when (firstLower) {
            "webtunnel" -> {
                if (tokens.size < 3) return null
                type = BridgeType.WEBTUNNEL
                endpointToken = tokens[1]
                fingerprintToken = tokens[2]
                paramStartIndex = 3
            }
            "obfs4" -> {
                if (tokens.size < 3) return null
                type = BridgeType.OBFS4
                endpointToken = tokens[1]
                fingerprintToken = tokens[2]
                paramStartIndex = 3
            }
            "meek_lite" -> {
                if (tokens.size < 3) return null
                type = BridgeType.MEEK_LITE
                endpointToken = tokens[1]
                fingerprintToken = tokens[2]
                paramStartIndex = 3
            }
            "snowflake" -> {
                if (tokens.size < 3) return null
                type = BridgeType.SNOWFLAKE
                endpointToken = tokens[1]
                fingerprintToken = tokens[2]
                paramStartIndex = 3
            }
            else -> {
                if (!FINGERPRINT_REGEX.matches(tokens[1])) return null
                type = BridgeType.VANILLA
                endpointToken = tokens[0]
                fingerprintToken = tokens[1]
                paramStartIndex = 2
            }
        }

        if (!FINGERPRINT_REGEX.matches(fingerprintToken)) return null

        val (host, port) = parseHostPort(endpointToken) ?: return null
        val isIpv6 = host.contains(':')
        val normalizedEndpoint = if (isIpv6) "[$host]:$port" else "$host:$port"
        val fingerprint = fingerprintToken.uppercase()

        // Rebuild safe torrc Bridge line from strictly validated, allowlisted key=value pairs only
        val safeParams = mutableListOf<String>()
        var validatedUrl: String? = null
        for (i in paramStartIndex until tokens.size) {
            val token = tokens[i]
            val eqIdx = token.indexOf('=')
            if (eqIdx <= 0) continue
            val key = token.substring(0, eqIdx).lowercase()
            val value = token.substring(eqIdx + 1)
            when (type) {
                BridgeType.WEBTUNNEL -> when (key) {
                    "url" -> if (isValidHttpsUrl(value)) {
                        validatedUrl = value
                        safeParams.add("url=$value")
                    } else return null
                    "ver" -> if (SAFE_VER_REGEX.matches(value)) safeParams.add("ver=$value")
                }
                BridgeType.OBFS4 -> when (key) {
                    "cert" -> if (SAFE_CERT_REGEX.matches(value)) safeParams.add("cert=$value")
                    "iat-mode" -> if (SAFE_IAT_REGEX.matches(value)) safeParams.add("iat-mode=$value")
                }
                BridgeType.MEEK_LITE -> when (key) {
                    "url" -> if (isValidHttpsUrl(value)) {
                        validatedUrl = value
                        safeParams.add("url=$value")
                    }
                    "front" -> if (HOSTNAME_REGEX.matches(value)) safeParams.add("front=$value")
                }
                BridgeType.SNOWFLAKE -> when (key) {
                    "url" -> if (isValidHttpsUrl(value)) safeParams.add("url=$value")
                    "front", "fronts", "ice", "fingerprint", "utls-imitate" -> {
                        if (SAFE_PARAM_VALUE_REGEX.matches(value)) safeParams.add("$key=$value")
                    }
                }
                BridgeType.VANILLA -> { /* no params allowed */ }
            }
        }

        if (type == BridgeType.WEBTUNNEL && validatedUrl == null) return null
        if (type == BridgeType.OBFS4 && safeParams.none { it.startsWith("cert=") }) return null

        val rebuiltLine = buildString {
            type.torTransport?.let { append(it).append(' ') }
            append(normalizedEndpoint).append(' ').append(fingerprint)
            if (safeParams.isNotEmpty()) {
                append(' ').append(safeParams.joinToString(" "))
            }
        }

        val url = validatedUrl ?: URL_PARAM_REGEX.find(rebuiltLine)?.groupValues?.getOrNull(1)
        var probeHost = host
        var probePort = port

        if (type == BridgeType.WEBTUNNEL && !url.isNullOrBlank()) {
            try {
                val uri = URI(url)
                if (!uri.host.isNullOrBlank()) probeHost = uri.host
                probePort = when {
                    uri.port in 1..65535 -> uri.port
                    else -> 443
                }
            } catch (_: Exception) {
                return null
            }
        }

        return Bridge(
            id = sha256Short("${source.name}:$rebuiltLine"),
            rawLine = rebuiltLine,
            type = type,
            source = source,
            orderIndex = orderIndex,
            host = host,
            port = port,
            fingerprint = fingerprint,
            url = url,
            probeHost = probeHost,
            probePort = probePort
        )
    }

    private fun isValidHttpsUrl(value: String): Boolean {
        if (!value.startsWith("https://", ignoreCase = true) || value.length > 384) return false
        return try {
            val uri = URI(value)
            val h = uri.host ?: return false
            uri.scheme.equals("https", ignoreCase = true) &&
                !isPrivateOrLoopbackHost(h) &&
                (uri.port == -1 || uri.port in 1..65535)
        } catch (_: Exception) {
            false
        }
    }

    fun isPrivateOrLoopbackHost(host: String): Boolean {
        val h = host.trim().lowercase().removePrefix("[").removeSuffix("]")
        if (h.isEmpty() || h == "localhost" || h.endsWith(".local") || h == "::1" || h == "0.0.0.0") {
            return true
        }
        if (IPV4_REGEX.matches(h)) {
            val parts = h.split('.').map { it.toIntOrNull() ?: return true }
            val a = parts[0]
            val b = parts[1]
            return a == 127 || a == 10 || a == 0 ||
                (a == 172 && b in 16..31) ||
                (a == 192 && b == 168) ||
                (a == 169 && b == 254)
        }
        return h.startsWith("fe80:") || h.startsWith("fc") || h.startsWith("fd")
    }

    private fun parseHostPort(token: String): Pair<String, Int>? {
        return try {
            if (token.startsWith("[")) {
                val close = token.indexOf(']')
                if (close <= 1) return null
                val host = token.substring(1, close)
                if (!IPV6_REGEX.matches(host)) return null
                val port = token.substring(close + 1).removePrefix(":").toIntOrNull() ?: return null
                if (port !in 1..65535) return null
                host to port
            } else {
                val colon = token.lastIndexOf(':')
                if (colon <= 0) return null
                val host = token.substring(0, colon)
                if (!IPV4_REGEX.matches(host) && !HOSTNAME_REGEX.matches(host)) return null
                val port = token.substring(colon + 1).toIntOrNull() ?: return null
                if (port !in 1..65535) return null
                host to port
            }
        } catch (_: Exception) {
            null
        }
    }

    private fun unescapeHtmlEntities(input: String): String {
        var s = input
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&nbsp;", " ")
        s = NUMERIC_DEC_ENTITY.replace(s) { m ->
            val code = m.groupValues[1].toIntOrNull()
            if (code != null && code in 32..126) code.toChar().toString() else ""
        }
        s = NUMERIC_HEX_ENTITY.replace(s) { m ->
            val code = m.groupValues[1].toIntOrNull(16)
            if (code != null && code in 32..126) code.toChar().toString() else ""
        }
        return s
    }

    private fun sha256Short(input: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(input.toByteArray(Charsets.UTF_8))
        return digest.take(8).joinToString("") { "%02x".format(it) }
    }
}
