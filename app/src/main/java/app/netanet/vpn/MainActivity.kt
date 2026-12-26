package app.netanet.vpn

import android.Manifest
import android.content.pm.PackageManager
import android.graphics.Color
import android.net.VpnService
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import app.netanet.vpn.data.AppLanguages
import app.netanet.vpn.ui.screens.HomeScreen
import app.netanet.vpn.ui.screens.OnboardingScreen
import app.netanet.vpn.ui.theme.NetanetTheme
import app.netanet.vpn.vpn.NetanetVpnService
import app.netanet.vpn.vpn.VpnOrchestrator

class MainActivity : ComponentActivity() {

    private val vpnPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.StartActivityForResult()
    ) { result ->
        if (result.resultCode == RESULT_OK) {
            NetanetVpnService.startConnectIntent(context = this)
        } else {
            VpnOrchestrator.appendLog("VPN permission denied by user")
        }
    }

    private val notificationPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { /* optional notification permission */ }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge(
            statusBarStyle = SystemBarStyle.dark(Color.BLACK),
            navigationBarStyle = SystemBarStyle.dark(Color.BLACK)
        )
        super.onCreate(savedInstanceState)

        requestNotificationPermissionIfNeeded()

        if (VpnOrchestrator.bridges.value.isEmpty()) {
            VpnOrchestrator.refreshBridges()
        }

        setContent {
            NetanetTheme {
                val settings = VpnOrchestrator.settings
                var onboardingDone by remember { mutableStateOf(settings.onboardingCompleted) }
                var langCode by remember { mutableStateOf(settings.languageCode) }
                val lang = remember(langCode) { AppLanguages.byCode(langCode) }

                if (!onboardingDone) {
                    OnboardingScreen(
                        onFinished = { chosenCode ->
                            settings.languageCode = chosenCode
                            settings.onboardingCompleted = true
                            langCode = chosenCode
                            onboardingDone = true
                        }
                    )
                } else {
                    val state by VpnOrchestrator.state.collectAsState()
                    val logs by VpnOrchestrator.logs.collectAsState()

                    HomeScreen(
                        state = state,
                        logs = logs,
                        lang = lang,
                        onConnect = { requestVpnAndConnect() },
                        onDisconnect = { NetanetVpnService.startDisconnectIntent(this@MainActivity) }
                    )
                }
            }
        }
    }

    private fun requestVpnAndConnect() {
        val prepareIntent = VpnService.prepare(this)
        if (prepareIntent != null) {
            vpnPermissionLauncher.launch(prepareIntent)
        } else {
            NetanetVpnService.startConnectIntent(context = this)
        }
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val granted = ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS
            ) == PackageManager.PERMISSION_GRANTED
            if (!granted) {
                notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }
    }
}
