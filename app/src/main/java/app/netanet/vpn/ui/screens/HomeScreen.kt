package app.netanet.vpn.ui.screens

import android.content.Intent
import android.net.Uri
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.netanet.vpn.data.LanguagePack
import app.netanet.vpn.model.VpnPhase
import app.netanet.vpn.model.VpnState
import app.netanet.vpn.ui.theme.NetanetColors
import app.netanet.vpn.ui.theme.OutfitFont
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlin.random.Random

private const val CIPHER_CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#/$*+=<>:_-~"
private const val TELEGRAM_URL = "https://t.me/netanetbaza"

@Composable
fun HomeScreen(
    state: VpnState,
    logs: List<String>,
    lang: LanguagePack,
    onConnect: () -> Unit,
    onDisconnect: () -> Unit
) {
    val context = LocalContext.current
    val haptic = LocalHapticFeedback.current
    val isIdle = state.phase == VpnPhase.DISCONNECTED || state.phase == VpnPhase.ERROR
    val isConnected = state.phase == VpnPhase.CONNECTED
    val isConnecting = state.isBusy && state.phase != VpnPhase.STOPPING
    val isDisconnecting = state.phase == VpnPhase.STOPPING

    var headlineText by remember { mutableStateOf("") }
    var canTapDisconnect by remember { mutableStateOf(false) }
    val headlineAlpha = remember { Animatable(0f) }
    val logAlpha = remember { Animatable(0f) }
    val hintAlpha = remember { Animatable(0f) }

    LaunchedEffect(state.phase) {
        when (state.phase) {
            VpnPhase.DISCONNECTED, VpnPhase.ERROR -> {
                headlineText = ""
                canTapDisconnect = false
                headlineAlpha.snapTo(0f)
                logAlpha.animateTo(0f, tween(500, easing = FastOutSlowInEasing))
                delay(3200L)
                while (isActive && (state.phase == VpnPhase.DISCONNECTED || state.phase == VpnPhase.ERROR)) {
                    hintAlpha.animateTo(0.46f, tween(900, easing = FastOutSlowInEasing))
                    delay(3200L)
                    hintAlpha.animateTo(0f, tween(1100, easing = FastOutSlowInEasing))
                    delay(5000L)
                }
            }

            VpnPhase.FETCHING_BRIDGES,
            VpnPhase.TESTING_WEBTUNNEL,
            VpnPhase.TESTING_TOP100,
            VpnPhase.STARTING_TOR,
            VpnPhase.ESTABLISHING_TUNNEL -> {
                canTapDisconnect = false
                hintAlpha.animateTo(0f, tween(250))
                headlineAlpha.animateTo(1f, tween(300))
                logAlpha.animateTo(1f, tween(450))
            }

            VpnPhase.CONNECTED -> {
                canTapDisconnect = false
                hintAlpha.animateTo(0f, tween(150))
                logAlpha.animateTo(1f, tween(350))
                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                headlineAlpha.snapTo(1f)
                scrambleReveal(
                    target = lang.connectedLabel,
                    durationMs = 950L,
                    onUpdate = { headlineText = it }
                )
                delay(2600L)
                scrambleReveal(
                    target = lang.disconnectLabel,
                    durationMs = 820L,
                    onUpdate = { headlineText = it }
                )
                canTapDisconnect = true
            }

            VpnPhase.STOPPING -> {
                canTapDisconnect = false
                hintAlpha.snapTo(0f)
                val startText = headlineText.ifBlank { lang.disconnectLabel }
                scrambleDissolve(
                    source = startText,
                    durationMs = 620L,
                    onUpdate = { headlineText = it },
                    onAlpha = { headlineAlpha.snapTo(it) }
                )
                logAlpha.animateTo(0f, tween(520, easing = FastOutSlowInEasing))
            }
        }
    }

    val logListState = rememberLazyListState()
    LaunchedEffect(logs.size) {
        if (logs.isNotEmpty() && !logListState.isScrollInProgress) {
            logListState.animateScrollToItem(logs.lastIndex)
        }
    }

    val openTelegram = {
        try {
            val intent = Intent(Intent.ACTION_VIEW, Uri.parse(TELEGRAM_URL)).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(intent)
        } catch (_: Exception) {
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(NetanetColors.Black)
            .then(
                if (isIdle) {
                    Modifier.pointerInput(Unit) {
                        detectTapGestures {
                            haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                            onConnect()
                        }
                    }
                } else {
                    Modifier
                }
            )
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .statusBarsPadding()
                .navigationBarsPadding(),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            // Centered smooth logo at top — tapping opens https://t.me/netanetbaza
            Box(
                modifier = Modifier
                    .padding(top = 28.dp, bottom = 14.dp, start = 24.dp, end = 24.dp)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        onClick = openTelegram
                    ),
                contentAlignment = Alignment.Center
            ) {
                Text(
                    text = "Netanet",
                    fontFamily = OutfitFont,
                    fontSize = 36.sp,
                    fontWeight = FontWeight.SemiBold,
                    letterSpacing = (-0.8).sp,
                    color = Color.White
                )
            }

            // While connecting: tapping the live percentage cancels and disconnects
            AnimatedVisibility(
                visible = isConnecting,
                enter = fadeIn(tween(260)),
                exit = fadeOut(tween(200))
            ) {
                Text(
                    text = "${state.progressPercent}%",
                    fontFamily = OutfitFont,
                    fontSize = 46.sp,
                    fontWeight = FontWeight.Medium,
                    letterSpacing = (-1.2).sp,
                    color = Color.White.copy(alpha = 0.92f),
                    modifier = Modifier
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClick = {
                                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                onDisconnect()
                            }
                        )
                        .padding(top = 18.dp, bottom = 16.dp, start = 28.dp, end = 28.dp)
                )
            }

            // Connected / Disconnecting: cipher reveal; ONLY tapping "Disconnect" disconnects
            if (isConnected || isDisconnecting) {
                Box(
                    modifier = Modifier
                        .padding(top = 22.dp, bottom = 18.dp, start = 28.dp, end = 28.dp)
                        .then(
                            if (isConnected && canTapDisconnect) {
                                Modifier.clickable(
                                    interactionSource = remember { MutableInteractionSource() },
                                    indication = null,
                                    onClick = {
                                        haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                                        onDisconnect()
                                    }
                                )
                            } else {
                                Modifier
                            }
                        ),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = headlineText,
                        fontFamily = OutfitFont,
                        fontSize = 32.sp,
                        fontWeight = FontWeight.Medium,
                        letterSpacing = (-0.3).sp,
                        color = Color.White,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.alpha(headlineAlpha.value)
                    )
                }
            }

            // Borderless scrollable English logs with NO visible scrollbar & soft edge fade
            if (logs.isNotEmpty() && (isConnecting || isConnected || isDisconnecting)) {
                Box(
                    modifier = Modifier
                        .weight(1f)
                        .fillMaxWidth()
                        .padding(horizontal = 24.dp)
                        .alpha(logAlpha.value)
                        .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                        .drawWithContent {
                            drawContent()
                            drawRect(
                                brush = Brush.verticalGradient(
                                    0f to Color.Transparent,
                                    0.07f to Color.Black,
                                    0.88f to Color.Black,
                                    1f to Color.Transparent
                                ),
                                blendMode = BlendMode.DstIn
                            )
                        }
                ) {
                    LazyColumn(
                        state = logListState,
                        modifier = Modifier.fillMaxSize(),
                        contentPadding = PaddingValues(top = 16.dp, bottom = 46.dp),
                        verticalArrangement = Arrangement.spacedBy(5.dp)
                    ) {
                        items(logs) { line ->
                            val isHighlight = line.contains("Connected successfully") ||
                                line.contains("Verified ") ||
                                line.contains("TUN up") ||
                                line.contains("Keepalive OK") ||
                                line.contains("OK [")
                            val isMuted = line.contains("FAIL ") ||
                                line.contains("WARN") ||
                                line.contains("ERROR") ||
                                line.contains("timeout")

                            Text(
                                text = line,
                                fontFamily = FontFamily.Monospace,
                                fontSize = 11.sp,
                                lineHeight = 15.sp,
                                color = when {
                                    isHighlight -> Color.White.copy(alpha = 0.88f)
                                    isMuted -> Color.White.copy(alpha = 0.36f)
                                    else -> Color.White.copy(alpha = 0.58f)
                                },
                                textAlign = TextAlign.Start,
                                modifier = Modifier.fillMaxWidth()
                            )
                        }
                    }
                }
            } else {
                Spacer(modifier = Modifier.weight(1f))
            }
        }

        if (hintAlpha.value > 0.01f) {
            Box(
                modifier = Modifier
                    .align(Alignment.BottomCenter)
                    .navigationBarsPadding()
                    .padding(bottom = 44.dp, start = 28.dp, end = 28.dp)
                    .alpha(hintAlpha.value)
            ) {
                Text(
                    text = lang.tapToConnectHint,
                    fontFamily = OutfitFont,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Normal,
                    color = Color.White,
                    textAlign = TextAlign.Center
                )
            }
        }
    }
}

private suspend fun scrambleReveal(
    target: String,
    durationMs: Long,
    onUpdate: (String) -> Unit
) {
    val len = target.length.coerceAtLeast(1)
    val frameMs = 34L
    val steps = (durationMs / frameMs).toInt().coerceAtLeast(8)
    for (step in 0..steps) {
        val progress = step.toFloat() / steps.toFloat()
        val resolvedCount = (progress * len).toInt()
        val sb = StringBuilder(len)
        for (i in 0 until len) {
            val ch = target[i]
            when {
                ch == ' ' -> sb.append(' ')
                i < resolvedCount -> sb.append(ch)
                else -> sb.append(CIPHER_CHARS[Random.nextInt(CIPHER_CHARS.length)])
            }
        }
        onUpdate(sb.toString())
        delay(frameMs)
    }
    onUpdate(target)
}

private suspend fun scrambleDissolve(
    source: String,
    durationMs: Long,
    onUpdate: (String) -> Unit,
    onAlpha: suspend (Float) -> Unit
) {
    val len = source.length.coerceAtLeast(1)
    val frameMs = 34L
    val steps = (durationMs / frameMs).toInt().coerceAtLeast(8)
    for (step in 0..steps) {
        val progress = step.toFloat() / steps.toFloat()
        val scrambledCount = (progress * len).toInt()
        val sb = StringBuilder(len)
        for (i in 0 until len) {
            val ch = source[i]
            when {
                ch == ' ' -> sb.append(' ')
                i >= len - scrambledCount -> sb.append(CIPHER_CHARS[Random.nextInt(CIPHER_CHARS.length)])
                else -> sb.append(ch)
            }
        }
        onUpdate(sb.toString())
        onAlpha((1f - progress).coerceIn(0f, 1f))
        delay(frameMs)
    }
    onUpdate("")
    onAlpha(0f)
}
