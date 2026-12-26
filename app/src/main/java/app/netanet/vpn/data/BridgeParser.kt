package app.netanet.vpn.data

import app.netanet.vpn.model.Bridge
import app.netanet.vpn.model.BridgeSource
import app.netanet.vpn.model.BridgeType
import java.net.URI
import java.security.MessageDigest

object BridgeParser {

    private val FINGERPRINT_REGEX = Regex("^[0-9A-Fa-f]{40}$")
    private val URL_PARAM_REGEX = Regex("url=([^\\s]+)")
    private val HTML_SCRIPT_STYLE_REGEX = Regex("(?is)<(script|style)[^>]*>.*?</\\1>")
    private val HTML_BREAK_REGEX = Regex("(?i)<br\\s*/?>|</(p|div|li|tr|pre|h[1-6])>")
    private val HTML_TAG_REGEX = Regex("<[^>]+>")
    private val NUMERIC_DEC_ENTITY = Regex("&#(\\d+);")
    private val NUMERIC_HEX_ENTITY = Regex("&#[xX]([0-9A-Fa-f]+);")

    // Fallback regex extractors in case a translation proxy merges multiple lines into one paragraph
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
        val lower = rawBody.take(1024).lowercase()
        val looksLikeHtml = lower.contains("<!doctype") ||
            lower.contains("<html") ||
            lower.contains("<body") ||
            lower.contains("<pre") ||
            rawBody.contains("<br", ignoreCase = true)

        if (!looksLikeHtml) return rawBody

        var text = HTML_SCRIPT_STYLE_REGEX.replace(rawBody, "\n")
        text = HTML_BREAK_REGEX.replace(text, "\n")
        text = HTML_TAG_REGEX.replace(text, " ")
        text = unescapeHtmlEntities(text)
        // Fix common whitespace injected by translators around '=' or '/' inside params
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

        // Pass 1: standard line-by-line parsing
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

        // Pass 2: inline regex extraction (handles HTML proxy pages that collapse newlines)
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
        val tokens = line.split(Regex("\\s+")).filter { it.isNotBlank() }
        if (tokens.size < 2) return null

        val firstLower = tokens[0].lowercase()
        val type: BridgeType
        val endpointToken: String
        val fingerprintToken: String

        when (firstLower) {
            "webtunnel" -> {
                if (tokens.size < 3) return null
                type = BridgeType.WEBTUNNEL
                endpointToken = tokens[1]
                fingerprintToken = tokens[2]
            }
            "obfs4" -> {
                if (tokens.size < 3) return null
                type = BridgeType.OBFS4
                endpointToken = tokens[1]
                fingerprintToken = tokens[2]
            }
            "meek_lite" -> {
                if (tokens.size < 3) return null
                type = BridgeType.MEEK_LITE
                endpointToken = tokens[1]
                fingerprintToken = tokens[2]
            }
            "snowflake" -> {
                if (tokens.size < 3) return null
                type = BridgeType.SNOWFLAKE
                endpointToken = tokens[1]
                fingerprintToken = tokens[2]
            }
            else -> {
                if (!FINGERPRINT_REGEX.matches(tokens[1])) return null
                type = BridgeType.VANILLA
                endpointToken = tokens[0]
                fingerprintToken = tokens[1]
            }
        }

        if (!FINGERPRINT_REGEX.matches(fingerprintToken) &&
            type != BridgeType.SNOWFLAKE &&
            type != BridgeType.MEEK_LITE
        ) {
            return null
        }

        val (host, port) = parseHostPort(endpointToken) ?: return null
        val fingerprint = fingerprintToken.uppercase()

        val url = URL_PARAM_REGEX.find(line)?.groupValues?.getOrNull(1)
        var probeHost = host
        var probePort = port

        if (type == BridgeType.WEBTUNNEL && !url.isNullOrBlank()) {
            try {
                val uri = URI(url)
                if (!uri.host.isNullOrBlank()) probeHost = uri.host
                probePort = when {
                    uri.port > 0 -> uri.port
                    uri.scheme.equals("http", ignoreCase = true) -> 80
                    else -> 443
                }
            } catch (_: Exception) {
            }
        }

        return Bridge(
            id = sha1Short("${source.name}:$line"),
            rawLine = line,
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

    private fun parseHostPort(token: String): Pair<String, Int>? {
        return try {
            if (token.startsWith("[")) {
                val close = token.indexOf(']')
                if (close <= 1) return null
                val host = token.substring(1, close)
                val port = token.substring(close + 1).removePrefix(":").toIntOrNull() ?: return null
                if (port !in 1..65535) return null
                host to port
            } else {
                val colon = token.lastIndexOf(':')
                if (colon <= 0) return null
                val host = token.substring(0, colon)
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
            m.groupValues[1].toIntOrNull()?.toChar()?.toString() ?: m.value
        }
        s = NUMERIC_HEX_ENTITY.replace(s) { m ->
            m.groupValues[1].toIntOrNull(16)?.toChar()?.toString() ?: m.value
        }
        return s
    }

    private fun sha1Short(input: String): String {
        val digest = MessageDigest.getInstance("SHA-1").digest(input.toByteArray())
        return digest.take(8).joinToString("") { "%02x".format(it) }
    }
}
