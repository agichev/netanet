package app.netanet.vpn.vpn

import android.content.Context
import app.netanet.vpn.BuildConfig
import app.netanet.vpn.data.AppSettings
import app.netanet.vpn.data.BridgeRepository
import app.netanet.vpn.model.Bridge
import app.netanet.vpn.model.BridgeSource
import app.netanet.vpn.model.BridgeStatus
import app.netanet.vpn.model.TrafficStats
import app.netanet.vpn.model.VpnPhase
import app.netanet.vpn.model.VpnState
import app.netanet.vpn.net.BridgeTester
import app.netanet.vpn.net.SocksProbe
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.lang.ref.WeakReference
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.atomic.AtomicInteger

object VpnOrchestrator {

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private lateinit var appContext: Context
    lateinit var settings: AppSettings
        private set
    private lateinit var repository: BridgeRepository
    private var torEngine: TorEngine? = null
    private var vpnServiceRef: WeakReference<NetanetVpnService>? = null

    private var connectJob: Job? = null
    private var pulseJob: Job? = null
    private var telemetryJob: Job? = null

    private val monotonicProgress = AtomicInteger(0)
    private val clockFormat = SimpleDateFormat("HH:mm:ss", Locale.US)

    private val _state = MutableStateFlow(VpnState())
    val state: StateFlow<VpnState> = _state.asStateFlow()

    private val _bridges = MutableStateFlow<List<Bridge>>(emptyList())
    val bridges: StateFlow<List<Bridge>> = _bridges.asStateFlow()

    private val _logs = MutableStateFlow<List<String>>(emptyList())
    val logs: StateFlow<List<String>> = _logs.asStateFlow()

    fun init(context: Context) {
        if (::appContext.isInitialized) return
        appContext = context.applicationContext
        settings = AppSettings(appContext)
        repository = BridgeRepository(appContext, settings)

        scope.launch {
            val cached = repository.loadCached()
            if (cached.bridges.isNotEmpty()) {
                _bridges.value = cached.bridges
                _state.update { it.copy(listsMeta = cached.meta) }
            }
        }
    }

    fun attachVpnService(service: NetanetVpnService) {
        vpnServiceRef = WeakReference(service)
    }

    fun detachVpnService(service: NetanetVpnService) {
        if (vpnServiceRef?.get() === service) {
            vpnServiceRef = null
        }
    }

    private fun advanceProgress(target: Int, cap: Int = 95) {
        val clamped = target.coerceIn(1, cap)
        while (true) {
            val current = monotonicProgress.get()
            if (clamped <= current) return
            if (monotonicProgress.compareAndSet(current, clamped)) {
                _state.update { st ->
                    if (st.isBusy) st.copy(progressPercent = clamped) else st
                }
                vpnServiceRef?.get()?.updateNotification("Netanet", "Connecting · $clamped%")
                return
            }
        }
    }

    private fun getOrCreateTorEngine(): TorEngine {
        torEngine?.let { return it }
        val engine = TorEngine(
            context = appContext,
            onLog = { appendLog(it) },
            onBootstrapProgress = { percent, summary ->
                val current = monotonicProgress.get()
                if (percent > 0 && _state.value.isBusy) {
                    val phaseBase = when (_state.value.phase) {
                        VpnPhase.STARTING_TOR -> maxOf(current, 28)
                        else -> current
                    }
                    val mapped = (phaseBase + ((94 - phaseBase) * (percent / 100f) * 0.45f)).toInt()
                    advanceProgress(mapped.coerceAtLeast(current + if (percent >= 25 && current < 92) 1 else 0), cap = 94)
                }
                if (summary.isNotBlank() && percent in 1..100) {
                    appendLog("Tor bootstrap $percent%: $summary")
                }
            }
        )
        torEngine = engine
        return engine
    }

    fun refreshBridges(onComplete: ((Boolean) -> Unit)? = null) {
        scope.launch {
            val result = repository.fetchLatest { }
            _bridges.value = result.bridges
            _state.update { it.copy(listsMeta = result.meta) }
            onComplete?.invoke(result.bridges.isNotEmpty())
        }
    }

    fun startConnect(specificBridgeId: String? = null, forceRefresh: Boolean = false) {
        connectJob?.cancel()
        pulseJob?.cancel()
        monotonicProgress.set(0)
        _logs.value = emptyList()

        connectJob = scope.launch {
            try {
                vpnServiceRef?.get()?.teardownTunnel()

                setBusyState(VpnPhase.FETCHING_BRIDGES, "Connecting")
                advanceProgress(3, cap = 95)
                appendLog("Netanet v${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE})")
                appendLog("Initializing connection pipeline")

                startMonotonicHeartbeat()

                var attemptPass = 1
                val maxPasses = 4

                while (isActive && attemptPass <= maxPasses) {
                    if (attemptPass > 1) {
                        appendLog("Starting retry cycle #$attemptPass")
                    }

                    var currentList = _bridges.value
                    if (forceRefresh || attemptPass > 1 || settings.autoRefreshOnConnect || currentList.isEmpty()) {
                        val loaded = repository.fetchLatest { appendLog(it) }
                        loaded.warnings.forEach { appendLog("WARN: $it") }
                        if (loaded.bridges.isNotEmpty()) {
                            currentList = loaded.bridges
                            _bridges.value = currentList
                            _state.update { it.copy(listsMeta = loaded.meta) }
                        }
                    }

                    if (currentList.isEmpty()) {
                        appendLog("Bridge lists empty, retrying in 3s...")
                        delay(3000L)
                        attemptPass++
                        continue
                    }

                    advanceProgress(8, cap = 95)

                    val webTunnels = _bridges.value.filter { it.source == BridgeSource.WEBTUNNEL_LIST }
                    val top100 = _bridges.value.filter { it.source == BridgeSource.TOP100_LIST }
                    val backupWebTunnels = _bridges.value.filter { it.source == BridgeSource.WEBTUNNEL_BACKUP }

                    val torTimeoutSec = (settings.torAttemptTimeoutSec + (attemptPass - 1) * 10).coerceAtMost(65)
                    val probeTimeoutMs = (settings.probeTimeoutMs + (attemptPass - 1) * 800).coerceAtMost(6000)

                    // Stage 1: Primary WebTunnel list (ALL tested first)
                    if (webTunnels.isNotEmpty()) {
                        appendLog("Stage 1/3: Probing primary WebTunnel (${webTunnels.size})")
                        val wtCandidates = probePhase(
                            phase = VpnPhase.TESTING_WEBTUNNEL,
                            list = webTunnels,
                            timeoutMs = probeTimeoutMs,
                            concurrency = 6,
                            startPct = 10,
                            endPct = 22
                        )

                        if (wtCandidates.isNotEmpty()) {
                            appendLog("Primary WebTunnel reachable: ${wtCandidates.size}/${webTunnels.size}")
                            val stepBudget = (38 - 22) / wtCandidates.size.coerceAtLeast(1)
                            for ((idx, candidate) in wtCandidates.withIndex()) {
                                if (!isActive) return@launch
                                advanceProgress(22 + idx * stepBudget, cap = 94)
                                if (attemptTorAndTunnel(candidate, torTimeoutSec)) {
                                    return@launch
                                }
                                advanceProgress(monotonicProgress.get() + 2, cap = 94)
                            }
                            appendLog("Primary WebTunnel exhausted, falling back to Top 100")
                        } else {
                            appendLog("No primary WebTunnel reachable, falling back to Top 100")
                            advanceProgress(24, cap = 94)
                        }
                    }

                    // Stage 2: Top 100 list
                    if (top100.isNotEmpty()) {
                        appendLog("Stage 2/3: Probing Top 100 (${top100.size})")
                        val topCandidates = probePhase(
                            phase = VpnPhase.TESTING_TOP100,
                            list = top100,
                            timeoutMs = probeTimeoutMs,
                            concurrency = 10,
                            startPct = 38,
                            endPct = 52
                        )

                        val pool = if (topCandidates.isNotEmpty()) topCandidates else top100.take(10)
                        appendLog("Top 100 candidates ready: ${pool.size}")
                        val stepBudget = (72 - 52) / pool.size.coerceAtLeast(1)
                        for ((idx, candidate) in pool.withIndex()) {
                            if (!isActive) return@launch
                            advanceProgress(52 + idx * stepBudget.coerceAtLeast(1), cap = 94)
                            if (attemptTorAndTunnel(candidate, torTimeoutSec)) {
                                return@launch
                            }
                            advanceProgress(monotonicProgress.get() + 1, cap = 94)
                        }
                    }

                    // Stage 3: Backup WebTunnel mirror (scriptzteam webtunnel_tested.txt)
                    if (backupWebTunnels.isNotEmpty()) {
                        appendLog("Stage 3/3: Probing backup WebTunnel mirror (${backupWebTunnels.size})")
                        val backupCandidates = probePhase(
                            phase = VpnPhase.TESTING_WEBTUNNEL,
                            list = backupWebTunnels,
                            timeoutMs = probeTimeoutMs,
                            concurrency = 10,
                            startPct = 72,
                            endPct = 82
                        )

                        if (backupCandidates.isNotEmpty()) {
                            appendLog("Backup WebTunnel reachable: ${backupCandidates.size}/${backupWebTunnels.size}")
                            val limited = backupCandidates.take(20)
                            val stepBudget = (93 - 82) / limited.size.coerceAtLeast(1)
                            for ((idx, candidate) in limited.withIndex()) {
                                if (!isActive) return@launch
                                advanceProgress(82 + idx * stepBudget.coerceAtLeast(1), cap = 94)
                                if (attemptTorAndTunnel(candidate, torTimeoutSec)) {
                                    return@launch
                                }
                                advanceProgress(monotonicProgress.get() + 1, cap = 94)
                            }
                        } else {
                            appendLog("No backup WebTunnel bridges reachable")
                        }
                    }

                    attemptPass++
                    if (attemptPass <= maxPasses) {
                        appendLog("Retrying in 2s...")
                        delay(2000L)
                    }
                }

                fail("Unable to establish connection")
            } catch (_: CancellationException) {
                appendLog("Connection cancelled by user")
            } catch (e: Exception) {
                fail("Error: ${e.message ?: e.javaClass.simpleName}")
            } finally {
                pulseJob?.cancel()
                pulseJob = null
            }
        }
    }

    private fun startMonotonicHeartbeat() {
        pulseJob?.cancel()
        pulseJob = scope.launch {
            while (isActive && _state.value.isBusy) {
                delay(2400L)
                val cur = monotonicProgress.get()
                if (cur in 1..93) {
                    advanceProgress(cur + 1, cap = 94)
                }
            }
        }
    }

    private suspend fun probePhase(
        phase: VpnPhase,
        list: List<Bridge>,
        timeoutMs: Int,
        concurrency: Int,
        startPct: Int,
        endPct: Int
    ): List<Bridge> {
        val total = list.size
        val counter = AtomicInteger(0)
        _state.update {
            it.copy(phase = phase, checkedInPhase = 0, totalInPhase = total)
        }

        val results = BridgeTester.probeAllSequentialPriority(
            bridges = list,
            timeoutMs = timeoutMs,
            concurrency = concurrency,
            onBridgeStarted = { },
            onBridgeFinished = { b, res ->
                val done = counter.incrementAndGet()
                val pct = startPct + ((endPct - startPct) * done / total.coerceAtLeast(1))
                advanceProgress(pct, cap = 94)
                val tag = when (b.source) {
                    BridgeSource.WEBTUNNEL_LIST -> "WT"
                    BridgeSource.WEBTUNNEL_BACKUP -> "BWT"
                    BridgeSource.TOP100_LIST -> "TOP"
                }
                if (res.reachable) {
                    appendLog("OK [$tag $done/$total] ${b.displayEndpoint} ${res.latencyMs ?: 0}ms")
                } else {
                    appendLog("FAIL [$tag $done/$total] ${b.displayEndpoint} (${res.error ?: "unreachable"})")
                }
            }
        )

        val map = results.associateBy { it.bridgeId }
        return list.mapNotNull { b ->
            val r = map[b.id] ?: return@mapNotNull null
            if (r.reachable) b.copy(latencyMs = r.latencyMs, status = BridgeStatus.REACHABLE) else null
        }.sortedBy { it.latencyMs ?: Long.MAX_VALUE }
    }

    private suspend fun attemptTorAndTunnel(bridge: Bridge, timeoutSec: Int): Boolean {
        val engine = getOrCreateTorEngine()
        _state.update {
            it.copy(phase = VpnPhase.STARTING_TOR, testingBridge = bridge)
        }

        val outcome = engine.tryConnectWithBridge(
            bridge = bridge,
            timeoutSec = timeoutSec
        )

        if (outcome == null || outcome.socksPort <= 0) {
            return false
        }

        advanceProgress(96, cap = 99)
        val socksPort = outcome.socksPort
        _state.update {
            it.copy(phase = VpnPhase.ESTABLISHING_TUNNEL)
        }
        appendLog("Starting virtual network interface...")

        val service = vpnServiceRef?.get()
        val tunOk = service?.startTunnel(socksPort) ?: false
        if (!tunOk) {
            return false
        }

        advanceProgress(99, cap = 99)
        monotonicProgress.set(100)
        pulseJob?.cancel()
        appendLog("Connected successfully")

        val activeBridge = bridge.copy(
            status = BridgeStatus.ACTIVE,
            latencyMs = outcome.checkLatencyMs ?: bridge.latencyMs
        )
        _state.update {
            it.copy(
                phase = VpnPhase.CONNECTED,
                statusTitle = "Connected",
                statusDetail = "",
                progressPercent = 100,
                torBootstrapPercent = 100,
                activeBridge = activeBridge,
                testingBridge = null,
                socksPort = socksPort,
                exitIp = outcome.exitIp,
                connectedSinceMs = System.currentTimeMillis(),
                traffic = TrafficStats(),
                errorMessage = null
            )
        }
        service.updateNotification("Netanet", "Connected")
        startLiveTelemetry(socksPort)
        return true
    }

    private fun startLiveTelemetry(socksPort: Int) {
        telemetryJob?.cancel()
        telemetryJob = scope.launch {
            var tick = 0
            while (isActive && _state.value.phase == VpnPhase.CONNECTED) {
                delay(5000L)
                tick++
                val st = _state.value
                val upSec = st.connectedSinceMs?.let { ((System.currentTimeMillis() - it) / 1000L).coerceAtLeast(0L) } ?: 0L
                val mm = upSec / 60L
                val ss = upSec % 60L
                val rxKb = st.traffic.rxSpeedBps / 1024.0
                val txKb = st.traffic.txSpeedBps / 1024.0
                val totalMb = (st.traffic.rxBytes + st.traffic.txBytes) / (1024.0 * 1024.0)
                val uptimeStr = String.format(Locale.US, "%02d:%02d", mm, ss)

                if (tick % 6 == 0) {
                    val check = SocksProbe.verify(socksPort, timeoutMs = 10_000)
                    if (check.ok) {
                        val ip = check.exitIp ?: st.exitIp ?: "ok"
                        appendLog("Keepalive OK · exit=$ip · rtt=${check.latencyMs ?: 0}ms")
                        if (check.exitIp != null) {
                            _state.update { it.copy(exitIp = check.exitIp) }
                        }
                    } else {
                        appendLog("WARN: Keepalive check failed (${check.error})")
                    }
                } else {
                    appendLog(
                        String.format(
                            Locale.US,
                            "uptime %s · rx %.1f KB/s · tx %.1f KB/s · total %.2f MB",
                            uptimeStr, rxKb, txKb, totalMb
                        )
                    )
                }
            }
        }
    }

    fun disconnect() {
        connectJob?.cancel()
        connectJob = null
        pulseJob?.cancel()
        pulseJob = null
        telemetryJob?.cancel()
        telemetryJob = null

        _state.update {
            it.copy(phase = VpnPhase.STOPPING, statusTitle = "Disconnecting", statusDetail = "")
        }
        appendLog("Closing tunnel...")
        scope.launch {
            delay(650L) // Let smooth disconnect dissolve animation finish cleanly
            monotonicProgress.set(0)
            try {
                torEngine?.stopTorOnly()
            } catch (_: Exception) {
            }
            _state.update {
                VpnState(
                    phase = VpnPhase.DISCONNECTED,
                    statusTitle = "Disconnected",
                    statusDetail = "",
                    progressPercent = 0,
                    listsMeta = it.listsMeta
                )
            }
            appendLog("Session ended")
        }
    }

    fun updateTraffic(stats: TrafficStats) {
        _state.update {
            if (it.phase == VpnPhase.CONNECTED) it.copy(traffic = stats) else it
        }
    }

    fun appendLog(message: String) {
        val pct = monotonicProgress.get().coerceIn(0, 100)
        val prefix = if (pct >= 100 || _state.value.phase == VpnPhase.CONNECTED) {
            "[${clockFormat.format(Date())}]"
        } else {
            String.format(Locale.US, "[%02d%%]", pct)
        }
        val line = "$prefix $message"
        _logs.update { current ->
            val next = current + line
            if (next.size > 350) next.takeLast(350) else next
        }
    }

    private fun setBusyState(phase: VpnPhase, title: String) {
        _state.update {
            it.copy(
                phase = phase,
                statusTitle = title,
                statusDetail = "",
                progressPercent = monotonicProgress.get(),
                errorMessage = null
            )
        }
        vpnServiceRef?.get()?.updateNotification("Netanet", "Connecting...")
    }

    private fun fail(message: String) {
        appendLog("ERROR: $message")
        pulseJob?.cancel()
        monotonicProgress.set(0)
        try {
            torEngine?.stopTorOnly()
        } catch (_: Exception) {
        }
        _state.update {
            it.copy(
                phase = VpnPhase.ERROR,
                statusTitle = "Failed",
                statusDetail = "",
                progressPercent = 0,
                testingBridge = null,
                activeBridge = null,
                errorMessage = message
            )
        }
        vpnServiceRef?.get()?.let {
            it.teardownTunnel()
            it.updateNotification("Netanet", "Disconnected")
        }
    }
}
