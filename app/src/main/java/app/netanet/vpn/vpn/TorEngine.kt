package app.netanet.vpn.vpn

import IPtProxy.Controller
import IPtProxy.IPtProxy
import IPtProxy.OnTransportEvents
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.ServiceConnection
import android.os.IBinder
import androidx.core.content.ContextCompat
import app.netanet.vpn.model.Bridge
import app.netanet.vpn.model.BridgeType
import app.netanet.vpn.net.SocksCheckResult
import app.netanet.vpn.net.SocksProbe
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import net.freehaven.tor.control.RawEventListener
import net.freehaven.tor.control.TorControlCommands
import net.freehaven.tor.control.TorControlConnection
import org.torproject.jni.TorService
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

data class TorConnectOutcome(
    val socksPort: Int,
    val exitIp: String?,
    val checkLatencyMs: Long?
)

class TorEngine(
    private val context: Context,
    private val onLog: (String) -> Unit,
    private val onBootstrapProgress: (Int, String) -> Unit
) {
    private val ptStateDir = File(context.noBackupFilesDir, "pt_state").apply { mkdirs() }
    private val startedTransports = ConcurrentHashMap.newKeySet<String>()
    private val bootstrapRegex = Regex("PROGRESS=(\\d+)")
    private val summaryRegex = Regex("SUMMARY=\"([^\"]+)\"")
    private val listenerPortRegex = Regex(":(\\d+)")

    @Volatile
    private var torService: TorService? = null
    @Volatile
    private var bound: Boolean = false
    @Volatile
    private var controlListenerRegistered: Boolean = false
    @Volatile
    private var receiverRegistered: Boolean = false
    @Volatile
    private var currentBootstrapDeferred: CompletableDeferred<Boolean>? = null
    @Volatile
    private var allowBootstrapComplete: Boolean = false
    private val latestBootstrapPercent = AtomicInteger(0)

    private val eventListener = RawEventListener { keyword, data ->
        handleTorEvent(keyword, data)
    }

    private val statusReceiver = object : BroadcastReceiver() {
        override fun onReceive(ctx: Context?, intent: Intent?) {
            when (intent?.action) {
                TorService.ACTION_STATUS -> {
                    val status = intent.getStringExtra(TorService.EXTRA_STATUS).orEmpty()
                    if (status.isNotBlank()) {
                        onLog("TorService status: $status")
                    }
                }
                TorService.ACTION_ERROR -> {
                    val err = intent.getStringExtra(Intent.EXTRA_TEXT) ?: "unknown error"
                    onLog("TorService error: $err")
                }
            }
        }
    }

    private var serviceReadyDeferred: CompletableDeferred<TorService>? = null

    private val serviceConnection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, service: IBinder?) {
            val localService = extractTorService(service)
            if (localService != null) {
                torService = localService
                serviceReadyDeferred?.complete(localService)
                onLog("TorService bound")
            } else {
                onLog("TorService binder cast failed")
            }
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            torService = null
            controlListenerRegistered = false
            onLog("TorService unbound")
        }
    }

    private fun extractTorService(binder: IBinder?): TorService? {
        if (binder == null) return null
        return try {
            val method = binder.javaClass.getMethod("getService")
            method.invoke(binder) as? TorService
        } catch (_: Exception) {
            null
        }
    }

    private fun getOrCreatePtController(): Controller {
        synchronized(Companion) {
            ptControllerSingleton?.let { return it }
            val created = Controller(
                ptStateDir.absolutePath,
                true,
                false,
                "INFO",
                object : OnTransportEvents {
                    override fun connected(name: String?) {
                        onLog("PT [$name] ready")
                    }

                    override fun error(name: String?, error: java.lang.Exception?) {
                        onLog("PT [$name] error: ${error?.message ?: "unknown"}")
                    }

                    override fun stopped(name: String?, error: java.lang.Exception?) {
                        val suffix = if (error != null) " (${error.message})" else ""
                        onLog("PT [$name] stopped$suffix")
                        if (name != null) startedTransports.remove(name)
                    }
                }
            )
            ptControllerSingleton = created
            return created
        }
    }

    private fun ensureTransportStarted(transport: String): Int {
        val controller = getOrCreatePtController()
        if (!startedTransports.contains(transport)) {
            controller.start(transport, "")
            startedTransports.add(transport)
            val port = controller.port(transport).toInt()
            onLog("PT [$transport] listening on 127.0.0.1:$port")
            return port
        }
        val port = controller.port(transport).toInt()
        if (port <= 0) {
            controller.start(transport, "")
            return controller.port(transport).toInt()
        }
        return port
    }

    private fun buildTransportPorts(neededTypes: Set<BridgeType>): Map<String, Int> {
        val ports = linkedMapOf<String, Int>()
        val requested = mutableSetOf<String>()
        neededTypes.forEach { t -> t.torTransport?.let { requested.add(it) } }
        requested.add(IPtProxy.Webtunnel)
        requested.add(IPtProxy.Obfs4)

        for (transport in requested) {
            try {
                val port = ensureTransportStarted(transport)
                if (port > 0) ports[transport] = port
            } catch (e: Exception) {
                onLog("PT [$transport] start failed: ${e.message}")
            }
        }
        return ports
    }

    private fun writeTorrc(bridge: Bridge, transportPorts: Map<String, Int>) {
        val torrcFile = TorService.getTorrc(context)
        torrcFile.parentFile?.mkdirs()

        val sb = StringBuilder()
        sb.appendLine("AvoidDiskWrites 1")
        sb.appendLine("ClientOnly 1")
        sb.appendLine("SafeLogging 1")
        sb.appendLine("SocksPolicy accept 127.0.0.1")
        sb.appendLine("SocksPolicy reject *")
        sb.appendLine("AutomapHostsOnResolve 1")
        sb.appendLine("VirtualAddrNetworkIPv4 10.192.0.0/10")
        sb.appendLine("CircuitBuildTimeout 20")
        sb.appendLine("LearnCircuitBuildTimeout 0")
        sb.appendLine("KeepalivePeriod 60")
        sb.appendLine("ConnectionPadding 0")
        sb.appendLine("UseBridges 1")
        transportPorts.forEach { (name, port) ->
            if (port in 1..65535) {
                sb.appendLine("ClientTransportPlugin $name socks5 127.0.0.1:$port")
            }
        }
        sb.appendLine("Bridge ${bridge.rawLine}")

        torrcFile.writeText(sb.toString())
        torrcFile.setReadable(false, false)
        torrcFile.setReadable(true, true)
        torrcFile.setWritable(false, false)
        torrcFile.setWritable(true, true)
        onLog("Wrote torrc for ${bridge.type.label.lowercase()} ${bridge.displayEndpoint}")
    }

    suspend fun tryConnectWithBridge(
        bridge: Bridge,
        timeoutSec: Int
    ): TorConnectOutcome? = withContext(Dispatchers.IO) {
        val ports = buildTransportPorts(setOf(bridge.type))
        if (bridge.type.torTransport != null && !ports.containsKey(bridge.type.torTransport)) {
            onLog("Transport ${bridge.type.torTransport} unavailable")
            return@withContext null
        }

        allowBootstrapComplete = false
        latestBootstrapPercent.set(0)
        val deferred = CompletableDeferred<Boolean>()
        currentBootstrapDeferred = deferred

        val service = torService
        val activeConn: TorControlConnection
        if (service == null || !bound) {
            writeTorrc(bridge, ports)
            val started = startAndBindTorService()
            if (started == null) {
                onLog("Failed to start TorService")
                return@withContext null
            }
            activeConn = waitForControlConnection(started, 20_000L) ?: run {
                onLog("Timed out waiting for control port")
                return@withContext null
            }
            attachControlListener(activeConn)
            try {
                activeConn.setConf(listOf("DisableNetwork 0"))
            } catch (_: Exception) {
            }
        } else {
            val conn = waitForControlConnection(service, 10_000L)
            if (conn == null) {
                onLog("Control port lost, restarting TorService...")
                stopTorOnly()
                writeTorrc(bridge, ports)
                val restarted = startAndBindTorService() ?: return@withContext null
                activeConn = waitForControlConnection(restarted, 20_000L) ?: return@withContext null
                attachControlListener(activeConn)
            } else {
                attachControlListener(conn)
                if (!switchBridgeLive(conn, bridge, ports)) {
                    return@withContext null
                }
                delay(500L)
                activeConn = conn
            }
        }

        allowBootstrapComplete = true
        onBootstrapProgress(5, "Connecting to ${bridge.displayEndpoint}")

        val timeoutMs = timeoutSec.toLong() * 1000L
        val bootstrapped = withTimeoutOrNull(timeoutMs) {
            var tick = 0
            while (!deferred.isCompleted) {
                if (tick % 2 == 0) {
                    try {
                        val phase = activeConn.getInfo("status/bootstrap-phase").orEmpty()
                        if (phase.isNotBlank()) parseBootstrapLine(phase)
                    } catch (_: Exception) {
                    }
                }
                tick++
                delay(1000L)
            }
            deferred.await()
        } ?: false

        allowBootstrapComplete = false

        if (!bootstrapped) {
            onLog("Bootstrap timeout on ${bridge.displayEndpoint} (${timeoutSec}s, max ${latestBootstrapPercent.get()}%)")
            return@withContext null
        }

        val socksPort = resolveActualSocksPort(activeConn)
        if (socksPort <= 0) {
            onLog("SOCKS5 listener not open")
            return@withContext null
        }

        onBootstrapProgress(98, "Verifying exit route via SOCKS5:$socksPort")
        onLog("Verifying exit traffic via SOCKS5 127.0.0.1:$socksPort...")

        var check: SocksCheckResult = SocksProbe.verify(socksPort, timeoutMs = 12_000)
        if (!check.ok) {
            delay(2000L)
            check = SocksProbe.verify(socksPort, timeoutMs = 12_000)
        }

        if (!check.ok) {
            onLog("Exit check failed on ${bridge.displayEndpoint}: ${check.error}")
            return@withContext null
        }

        val ipSuffix = check.exitIp?.let { " exit=$it" } ?: ""
        onLog("Verified ${bridge.type.label.lowercase()} ${bridge.displayEndpoint} socks=$socksPort$ipSuffix rtt=${check.latencyMs ?: 0}ms")
        TorConnectOutcome(
            socksPort = socksPort,
            exitIp = check.exitIp,
            checkLatencyMs = check.latencyMs
        )
    }

    private fun switchBridgeLive(
        conn: TorControlConnection,
        bridge: Bridge,
        transportPorts: Map<String, Int>
    ): Boolean {
        return try {
            conn.setConf(listOf("DisableNetwork 1"))
            try {
                conn.resetConf(listOf("Bridge"))
            } catch (_: Exception) {
            }
            val conf = mutableListOf(
                "UseBridges 1",
                "Bridge ${bridge.rawLine}"
            )
            transportPorts.forEach { (name, port) ->
                conf.add("ClientTransportPlugin $name socks5 127.0.0.1:$port")
            }
            conn.setConf(conf)
            try {
                conn.dropGuards()
            } catch (_: Exception) {
            }
            try {
                conn.dropTimeouts()
            } catch (_: Exception) {
            }
            conn.setConf(listOf("DisableNetwork 0"))
            try {
                conn.signal(TorControlCommands.SIGNAL_NEWNYM)
            } catch (_: Exception) {
            }
            onLog("Switched bridge -> ${bridge.type.label.lowercase()} ${bridge.displayEndpoint}")
            true
        } catch (e: Exception) {
            onLog("Bridge switch failed: ${e.message}")
            false
        }
    }

    suspend fun resolveActualSocksPort(conn: TorControlConnection? = torService?.torControlConnection): Int {
        return withTimeoutOrNull(8_000L) {
            while (true) {
                val fromInfo = try {
                    conn?.getInfo("net/listeners/socks")?.let { parseSocksListenerPort(it) } ?: 0
                } catch (_: Exception) {
                    0
                }
                if (fromInfo > 0) return@withTimeoutOrNull fromInfo

                val fromService = try {
                    torService?.socksPort ?: 0
                } catch (_: Exception) {
                    0
                }
                if (fromService > 0) return@withTimeoutOrNull fromService
                delay(250L)
            }
            @Suppress("UNREACHABLE_CODE")
            0
        } ?: 0
    }

    private fun parseSocksListenerPort(raw: String): Int {
        val firstToken = raw.trim().split(Regex("\\s+")).firstOrNull().orEmpty().trim('"')
        val match = listenerPortRegex.findAll(firstToken).lastOrNull() ?: return 0
        return match.groupValues[1].toIntOrNull() ?: 0
    }

    private suspend fun startAndBindTorService(): TorService? {
        registerReceiverIfNeeded()
        val deferred = CompletableDeferred<TorService>()
        serviceReadyDeferred = deferred

        val intent = Intent(context, TorService::class.java).apply {
            action = TorService.ACTION_START
        }
        try {
            context.startService(intent)
            bound = context.bindService(intent, serviceConnection, Context.BIND_AUTO_CREATE)
        } catch (e: Exception) {
            onLog("TorService start failed: ${e.message}")
            return null
        }

        return withTimeoutOrNull(15_000L) {
            deferred.await()
        }
    }

    private suspend fun waitForControlConnection(
        service: TorService,
        timeoutMs: Long
    ): TorControlConnection? {
        return withTimeoutOrNull(timeoutMs) {
            while (true) {
                val conn = try {
                    service.torControlConnection
                } catch (_: Exception) {
                    null
                }
                if (conn != null) return@withTimeoutOrNull conn
                delay(300L)
            }
            @Suppress("UNREACHABLE_CODE")
            null
        }
    }

    private fun attachControlListener(conn: TorControlConnection) {
        if (controlListenerRegistered) return
        try {
            conn.addRawEventListener(eventListener)
            conn.setEvents(listOf("STATUS_CLIENT", "NOTICE", "WARN", "ERR"))
            controlListenerRegistered = true
        } catch (e: Exception) {
            onLog("Control event subscribe failed: ${e.message}")
        }
    }

    private fun handleTorEvent(keyword: String, data: String) {
        when (keyword) {
            "STATUS_CLIENT" -> {
                if (data.contains("BOOTSTRAP")) parseBootstrapLine(data)
            }
            "NOTICE" -> {
                if (data.contains("Bootstrapped")) parseBootstrapLine(data)
                if (data.length <= 220) onLog("TOR: $data")
            }
            "WARN" -> onLog("TOR WARN: ${data.take(220)}")
            "ERR" -> onLog("TOR ERR: ${data.take(220)}")
        }
    }

    private fun parseBootstrapLine(line: String) {
        val percent = bootstrapRegex.find(line)?.groupValues?.getOrNull(1)?.toIntOrNull()
            ?: Regex("Bootstrapped\\s+(\\d+)%").find(line)?.groupValues?.getOrNull(1)?.toIntOrNull()
            ?: return
        val summary = summaryRegex.find(line)?.groupValues?.getOrNull(1)
            ?: line.substringAfter("%", "").trim().trim('(', ')').ifBlank { "Bootstrapping" }

        if (percent >= latestBootstrapPercent.get()) {
            latestBootstrapPercent.set(percent)
        }
        onBootstrapProgress(percent, summary)

        if (allowBootstrapComplete && percent >= 100) {
            currentBootstrapDeferred?.complete(true)
        }
    }

    private fun registerReceiverIfNeeded() {
        if (receiverRegistered) return
        val filter = IntentFilter().apply {
            addAction(TorService.ACTION_STATUS)
            addAction(TorService.ACTION_ERROR)
        }
        ContextCompat.registerReceiver(
            context,
            statusReceiver,
            filter,
            ContextCompat.RECEIVER_NOT_EXPORTED
        )
        receiverRegistered = true
    }

    fun stopTorOnly() {
        allowBootstrapComplete = false
        currentBootstrapDeferred?.complete(false)
        controlListenerRegistered = false
        try {
            torService?.torControlConnection?.removeRawEventListener(eventListener)
        } catch (_: Exception) {
        }
        if (bound) {
            try {
                context.unbindService(serviceConnection)
            } catch (_: Exception) {
            }
            bound = false
        }
        try {
            context.stopService(Intent(context, TorService::class.java))
        } catch (_: Exception) {
        }
        torService = null
    }

    companion object {
        @Volatile
        private var ptControllerSingleton: Controller? = null
    }
}
