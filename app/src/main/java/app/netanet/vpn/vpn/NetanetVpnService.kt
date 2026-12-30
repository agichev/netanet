package app.netanet.vpn.vpn

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.VpnService
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.core.app.NotificationCompat
import app.netanet.vpn.MainActivity
import app.netanet.vpn.NetanetApp
import app.netanet.vpn.R
import app.netanet.vpn.data.RussianApps
import app.netanet.vpn.model.TrafficStats
import hev.htproxy.TProxyService
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import java.io.File

class NetanetVpnService : VpnService() {

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var tunInterface: ParcelFileDescriptor? = null
    private var statsJob: Job? = null
    private var lastHevLogPos: Long = 0L
    private val hevLogFile: File
        get() = File(filesDir, "hev-tunnel.log")

    override fun onCreate() {
        super.onCreate()
        activeInstance = this
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val action = intent?.action ?: ACTION_CONNECT

        if (action == ACTION_DISCONNECT) {
            startForegroundCompat("Netanet", "Disconnecting...")
            serviceScope.launch {
                VpnOrchestrator.disconnect()
                teardownTunnel()
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
            return START_NOT_STICKY
        }

        startForegroundCompat("Netanet", "Connecting...")

        val bridgeId = intent?.getStringExtra(EXTRA_BRIDGE_ID)
        val forceRefresh = intent?.getBooleanExtra(EXTRA_FORCE_REFRESH, false) ?: false

        VpnOrchestrator.attachVpnService(this)
        VpnOrchestrator.startConnect(
            specificBridgeId = bridgeId,
            forceRefresh = forceRefresh
        )

        return START_STICKY
    }

    fun startTunnel(socksPort: Int): Boolean {
        teardownTunnel()

        return try {
            val builder = Builder()
                .setSession("Netanet")
                .setMtu(1500)
                .addAddress("172.19.0.1", 30)
                .addAddress("fd00:1::1", 126)
                .addDnsServer("172.19.0.2")
                .addRoute("0.0.0.0", 0)
                .addRoute("::", 0)

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                builder.setMetered(false)
            }

            builder.addDisallowedApplication(packageName)

            var bypassedCount = 0
            for (pkg in RussianApps.packages) {
                try {
                    builder.addDisallowedApplication(pkg)
                    bypassedCount++
                } catch (_: PackageManager.NameNotFoundException) {
                    // App not installed on this device
                } catch (_: Exception) {
                }
            }
            if (bypassedCount > 0) {
                VpnOrchestrator.appendLog("Split-tunnel: bypassed $bypassedCount local apps")
            }

            val pfd = builder.establish()
                ?: throw IllegalStateException("VpnService.Builder.establish() returned null")
            tunInterface = pfd

            try {
                if (hevLogFile.exists()) hevLogFile.writeText("")
            } catch (_: Exception) {
            }
            lastHevLogPos = 0L

            if (socksPort !in 1..65535) {
                throw IllegalStateException("Invalid SOCKS5 port: $socksPort")
            }
            val configFile = File(filesDir, "hev-tunnel.yaml")
            configFile.writeText(buildTunnelConfigYaml(socksPort))
            configFile.setReadable(false, false)
            configFile.setReadable(true, true)
            configFile.setWritable(false, false)
            configFile.setWritable(true, true)

            val started = TProxyService.TProxyStartService(configFile.absolutePath, pfd.fd)
            if (!started) {
                drainHevLog()
                throw IllegalStateException("TProxyStartService returned false")
            }

            Thread.sleep(250L)
            drainHevLog()
            if (!TProxyService.TProxyIsRunning()) {
                throw IllegalStateException("hev-socks5-tunnel exited immediately")
            }

            startStatsPolling()
            VpnOrchestrator.appendLog("TUN up (hev-socks5-tunnel 2.21.0, socks5=127.0.0.1:$socksPort, mapdns=172.19.0.2)")
            true
        } catch (e: Throwable) {
            VpnOrchestrator.appendLog("TUN error: ${e.message}")
            drainHevLog()
            teardownTunnel()
            false
        }
    }

    private fun buildTunnelConfigYaml(socksPort: Int): String {
        val logPath = hevLogFile.absolutePath.replace("'", "''")
        return """
            tunnel:
              name: tun0
              mtu: 1500
              multi-queue: false
              ipv4: 172.19.0.1
              ipv6: 'fd00:1::1'
              icmp: 'off'

            socks5:
              port: $socksPort
              address: 127.0.0.1
              udp: 'udp'

            mapdns:
              address: 172.19.0.2
              port: 53
              network: 198.18.0.0
              netmask: 255.254.0.0
              cache-size: 10000

            misc:
              task-stack-size: 86016
              connect-timeout: 15000
              tcp-read-write-timeout: 300000
              log-file: '$logPath'
              log-level: warn
        """.trimIndent()
    }

    private fun startStatsPolling() {
        statsJob?.cancel()
        statsJob = serviceScope.launch {
            var prevRx = 0L
            var prevTx = 0L
            var prevTime = System.currentTimeMillis()
            while (isActive) {
                delay(1000L)
                val running = try {
                    TProxyService.TProxyIsRunning()
                } catch (_: Throwable) {
                    false
                }
                drainHevLog()
                if (!running) {
                    VpnOrchestrator.appendLog("hev-socks5-tunnel stopped")
                    break
                }

                val now = System.currentTimeMillis()
                val dtSec = ((now - prevTime).coerceAtLeast(250L)) / 1000.0
                val raw = try {
                    TProxyService.TProxyGetStats()
                } catch (_: Throwable) {
                    null
                }
                if (raw != null && raw.size >= 4) {
                    val tx = raw[1].coerceAtLeast(0L)
                    val rx = raw[3].coerceAtLeast(0L)
                    val rxSpeed = ((rx - prevRx).coerceAtLeast(0L) / dtSec).toLong()
                    val txSpeed = ((tx - prevTx).coerceAtLeast(0L) / dtSec).toLong()
                    prevRx = rx
                    prevTx = tx
                    prevTime = now
                    VpnOrchestrator.updateTraffic(
                        TrafficStats(
                            rxBytes = rx,
                            txBytes = tx,
                            rxSpeedBps = rxSpeed,
                            txSpeedBps = txSpeed
                        )
                    )
                }
            }
        }
    }

    private fun drainHevLog() {
        try {
            if (!hevLogFile.exists()) return
            val len = hevLogFile.length()
            if (len > 256 * 1024L) {
                hevLogFile.writeText("")
                lastHevLogPos = 0L
                return
            }
            if (len <= lastHevLogPos) return
            val toRead = (len - lastHevLogPos).coerceAtMost(16 * 1024L).toInt()
            val buf = ByteArray(toRead)
            hevLogFile.inputStream().use { inp ->
                if (lastHevLogPos > 0) inp.skip(lastHevLogPos)
                val read = inp.read(buf, 0, toRead)
                if (read <= 0) return
                lastHevLogPos += read
                String(buf, 0, read, Charsets.UTF_8).lineSequence()
                    .map { it.trim() }
                    .filter { it.isNotEmpty() }
                    .take(20)
                    .forEach { VpnOrchestrator.appendLog("HEV: $it") }
            }
        } catch (_: Exception) {
        }
    }

    fun teardownTunnel() {
        statsJob?.cancel()
        statsJob = null

        try {
            if (TProxyService.TProxyIsRunning()) {
                TProxyService.TProxyStopService()
                val deadline = System.currentTimeMillis() + 1500L
                while (TProxyService.TProxyIsRunning() && System.currentTimeMillis() < deadline) {
                    Thread.sleep(50L)
                }
            }
        } catch (_: Throwable) {
        }

        try {
            tunInterface?.close()
        } catch (_: Exception) {
        }
        tunInterface = null
    }

    fun updateNotification(title: String, detail: String) {
        val manager = getSystemService(NotificationManager::class.java)
        manager?.notify(NOTIFICATION_ID, buildNotification(title, detail))
    }

    private fun startForegroundCompat(title: String, detail: String) {
        val notification = buildNotification(title, detail)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun buildNotification(title: String, detail: String): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val stopIntent = PendingIntent.getService(
            this,
            1,
            Intent(this, NetanetVpnService::class.java).apply {
                action = ACTION_DISCONNECT
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        return NotificationCompat.Builder(this, NetanetApp.VPN_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_stat_netanet)
            .setContentTitle(title)
            .setContentText(detail)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setColor(0xFFFFFFFF.toInt())
            .setContentIntent(openIntent)
            .addAction(0, "Disconnect", stopIntent)
            .build()
    }

    override fun onRevoke() {
        VpnOrchestrator.appendLog("VPN permission revoked by system")
        serviceScope.launch {
            VpnOrchestrator.disconnect()
            teardownTunnel()
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
        }
        super.onRevoke()
    }

    override fun onDestroy() {
        teardownTunnel()
        VpnOrchestrator.detachVpnService(this)
        activeInstance = null
        serviceScope.cancel()
        super.onDestroy()
    }

    companion object {
        const val ACTION_CONNECT = "app.netanet.vpn.ACTION_CONNECT"
        const val ACTION_DISCONNECT = "app.netanet.vpn.ACTION_DISCONNECT"
        const val EXTRA_BRIDGE_ID = "extra_bridge_id"
        const val EXTRA_FORCE_REFRESH = "extra_force_refresh"
        private const val NOTIFICATION_ID = 1001

        @Volatile
        var activeInstance: NetanetVpnService? = null

        fun startConnectIntent(
            context: Context,
            specificBridgeId: String? = null,
            forceRefresh: Boolean = false
        ) {
            val intent = Intent(context, NetanetVpnService::class.java).apply {
                action = ACTION_CONNECT
                specificBridgeId?.let { putExtra(EXTRA_BRIDGE_ID, it) }
                putExtra(EXTRA_FORCE_REFRESH, forceRefresh)
            }
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun startDisconnectIntent(context: Context) {
            val intent = Intent(context, NetanetVpnService::class.java).apply {
                action = ACTION_DISCONNECT
            }
            context.startService(intent)
        }
    }
}
