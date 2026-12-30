package app.netanet.vpn.data

import android.content.Context

class AppSettings(context: Context) {

    private val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    var webTunnelUrl: String
        get() = prefs.getString(KEY_WEBTUNNEL_URL, DEFAULT_WEBTUNNEL_URL).orEmpty()
            .takeIf { it.startsWith("https://", ignoreCase = true) }
            ?: DEFAULT_WEBTUNNEL_URL
        set(value) {
            val trimmed = value.trim()
            if (trimmed.startsWith("https://", ignoreCase = true)) {
                prefs.edit().putString(KEY_WEBTUNNEL_URL, trimmed).apply()
            }
        }

    var top100Url: String
        get() = prefs.getString(KEY_TOP100_URL, DEFAULT_TOP100_URL).orEmpty()
            .takeIf { it.startsWith("https://", ignoreCase = true) }
            ?: DEFAULT_TOP100_URL
        set(value) {
            val trimmed = value.trim()
            if (trimmed.startsWith("https://", ignoreCase = true)) {
                prefs.edit().putString(KEY_TOP100_URL, trimmed).apply()
            }
        }

    var autoRefreshOnConnect: Boolean
        get() = prefs.getBoolean(KEY_AUTO_REFRESH, true)
        set(value) = prefs.edit().putBoolean(KEY_AUTO_REFRESH, value).apply()

    var strictWebTunnelFirst: Boolean
        get() = prefs.getBoolean(KEY_STRICT_WEBTUNNEL, true)
        set(value) = prefs.edit().putBoolean(KEY_STRICT_WEBTUNNEL, value).apply()

    var probeTimeoutMs: Int
        get() = prefs.getInt(KEY_PROBE_TIMEOUT_MS, DEFAULT_PROBE_TIMEOUT_MS).coerceIn(1000, 10000)
        set(value) = prefs.edit().putInt(KEY_PROBE_TIMEOUT_MS, value.coerceIn(1000, 10000)).apply()

    var torAttemptTimeoutSec: Int
        get() = prefs.getInt(KEY_TOR_ATTEMPT_TIMEOUT_SEC, DEFAULT_TOR_ATTEMPT_TIMEOUT_SEC).coerceIn(15, 90)
        set(value) = prefs.edit().putInt(KEY_TOR_ATTEMPT_TIMEOUT_SEC, value.coerceIn(15, 90)).apply()

    var languageCode: String
        get() = prefs.getString(KEY_LANGUAGE_CODE, "en").orEmpty().ifBlank { "en" }
        set(value) = prefs.edit().putString(KEY_LANGUAGE_CODE, value.trim()).apply()

    var onboardingCompleted: Boolean
        get() = prefs.getBoolean(KEY_ONBOARDING_COMPLETED, false)
        set(value) = prefs.edit().putBoolean(KEY_ONBOARDING_COMPLETED, value).apply()

    fun resetUrls() {
        prefs.edit()
            .putString(KEY_WEBTUNNEL_URL, DEFAULT_WEBTUNNEL_URL)
            .putString(KEY_TOP100_URL, DEFAULT_TOP100_URL)
            .apply()
    }

    companion object {
        private const val PREFS_NAME = "netanet_settings"
        private const val KEY_WEBTUNNEL_URL = "webtunnel_url"
        private const val KEY_TOP100_URL = "top100_url"
        private const val KEY_AUTO_REFRESH = "auto_refresh_on_connect"
        private const val KEY_STRICT_WEBTUNNEL = "strict_webtunnel_first"
        private const val KEY_PROBE_TIMEOUT_MS = "probe_timeout_ms"
        private const val KEY_TOR_ATTEMPT_TIMEOUT_SEC = "tor_attempt_timeout_sec"
        private const val KEY_LANGUAGE_CODE = "language_code"
        private const val KEY_ONBOARDING_COMPLETED = "onboarding_completed"

        const val DEFAULT_WEBTUNNEL_URL =
            "https://raw.githack.com/igareck/vpn-configs-for-russia/main/TOR-BRIDGES/TOR_BRIDGES_WEBTUNNEL.txt"
        const val DEFAULT_TOP100_URL =
            "https://github.com/igareck/vpn-configs-for-russia/blob/main/TOR-BRIDGES/TOR_BRIDGES_TOP100.txt"

        const val DEFAULT_PROBE_TIMEOUT_MS = 2800
        const val DEFAULT_TOR_ATTEMPT_TIMEOUT_SEC = 35
    }
}
