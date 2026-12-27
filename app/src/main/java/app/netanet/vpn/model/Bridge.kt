package app.netanet.vpn.model

enum class BridgeType(val label: String, val torTransport: String?) {
    WEBTUNNEL("WEBTUNNEL", "webtunnel"),
    OBFS4("OBFS4", "obfs4"),
    MEEK_LITE("MEEK", "meek_lite"),
    SNOWFLAKE("SNOWFLAKE", "snowflake"),
    VANILLA("DIRECT", null)
}

enum class BridgeSource(val label: String) {
    WEBTUNNEL_LIST("WebTunnel"),
    WEBTUNNEL_BACKUP("WebTunnel Backup"),
    TOP100_LIST("Top 100")
}

enum class BridgeStatus(val label: String) {
    UNTESTED("Не проверен"),
    TESTING("Проверка..."),
    REACHABLE("Доступен"),
    TOR_TESTING("Тест Tor..."),
    ACTIVE("Активный"),
    FAILED("Недоступен")
}

data class Bridge(
    val id: String,
    val rawLine: String,
    val type: BridgeType,
    val source: BridgeSource,
    val orderIndex: Int,
    val host: String,
    val port: Int,
    val fingerprint: String,
    val url: String? = null,
    val probeHost: String = host,
    val probePort: Int = port,
    val status: BridgeStatus = BridgeStatus.UNTESTED,
    val latencyMs: Long? = null,
    val lastError: String? = null
) {
    val displayEndpoint: String
        get() = if (type == BridgeType.WEBTUNNEL && !url.isNullOrBlank()) {
            url.removePrefix("https://").removePrefix("http://").trimEnd('/')
        } else {
            "$host:$port"
        }

    val shortFingerprint: String
        get() = if (fingerprint.length >= 10) fingerprint.take(10) else fingerprint
}

enum class VpnPhase {
    DISCONNECTED,
    FETCHING_BRIDGES,
    TESTING_WEBTUNNEL,
    TESTING_TOP100,
    STARTING_TOR,
    ESTABLISHING_TUNNEL,
    CONNECTED,
    STOPPING,
    ERROR
}

data class BridgeListsMeta(
    val webTunnelCount: Int = 0,
    val webTunnelBackupCount: Int = 0,
    val top100Count: Int = 0,
    val lastUpdatedEpochMs: Long? = null,
    val usedCache: Boolean = false
)

data class TrafficStats(
    val rxBytes: Long = 0L,
    val txBytes: Long = 0L,
    val rxSpeedBps: Long = 0L,
    val txSpeedBps: Long = 0L
)

data class VpnState(
    val phase: VpnPhase = VpnPhase.DISCONNECTED,
    val statusTitle: String = "Отключено",
    val statusDetail: String = "Готов к поиску рабочего моста",
    val progressPercent: Int = 0,
    val torBootstrapPercent: Int = 0,
    val activeBridge: Bridge? = null,
    val testingBridge: Bridge? = null,
    val checkedInPhase: Int = 0,
    val totalInPhase: Int = 0,
    val connectedSinceMs: Long? = null,
    val socksPort: Int = 0,
    val exitIp: String? = null,
    val isCheckingNetwork: Boolean = false,
    val traffic: TrafficStats = TrafficStats(),
    val listsMeta: BridgeListsMeta = BridgeListsMeta(),
    val isScanningAll: Boolean = false,
    val errorMessage: String? = null
) {
    val isBusy: Boolean
        get() = phase == VpnPhase.FETCHING_BRIDGES ||
            phase == VpnPhase.TESTING_WEBTUNNEL ||
            phase == VpnPhase.TESTING_TOP100 ||
            phase == VpnPhase.STARTING_TOR ||
            phase == VpnPhase.ESTABLISHING_TUNNEL ||
            phase == VpnPhase.STOPPING

    val isConnected: Boolean
        get() = phase == VpnPhase.CONNECTED
}
