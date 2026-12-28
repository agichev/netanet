package app.netanet.vpn.ui.screens

import android.content.Intent
import android.net.Uri
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.core.FastOutSlowInEasing
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.netanet.vpn.data.AppLanguages
import app.netanet.vpn.data.LanguagePack
import app.netanet.vpn.ui.theme.NetanetColors
import app.netanet.vpn.ui.theme.OutfitFont

@Composable
fun OnboardingScreen(
    onFinished: (String) -> Unit
) {
    val systemCode = remember { AppLanguages.detectSystemLanguageCode() }
    var selectedCode by remember { mutableStateOf("en") } // English by default as requested
    var step by remember { mutableIntStateOf(0) } // 0 = language, 1 = cultural symbol + purpose
    val selectedLang = remember(selectedCode) { AppLanguages.byCode(selectedCode) }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(NetanetColors.Black)
            .statusBarsPadding()
            .navigationBarsPadding()
    ) {
        AnimatedContent(
            targetState = step,
            transitionSpec = {
                fadeIn(tween(420, easing = FastOutSlowInEasing)) togetherWith
                    fadeOut(tween(260, easing = FastOutSlowInEasing))
            },
            label = "onboardingStep"
        ) { currentStep ->
            if (currentStep == 0) {
                LanguageStep(
                    selectedCode = selectedCode,
                    systemCode = systemCode,
                    continueLabel = selectedLang.continueLabel,
                    onSelect = { selectedCode = it },
                    onContinue = { step = 1 }
                )
            } else {
                PurposeStep(
                    lang = selectedLang,
                    onBack = { step = 0 },
                    onConfirm = { onFinished(selectedLang.code) }
                )
            }
        }
    }
}

@Composable
private fun LanguageStep(
    selectedCode: String,
    systemCode: String?,
    continueLabel: String,
    onSelect: (String) -> Unit,
    onContinue: () -> Unit
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 28.dp),
        horizontalAlignment = Alignment.CenterHorizontally
    ) {
        Spacer(modifier = Modifier.height(28.dp))

        val ctx = LocalContext.current
        Text(
            text = "Netanet",
            fontFamily = OutfitFont,
            fontSize = 36.sp,
            fontWeight = FontWeight.SemiBold,
            letterSpacing = (-0.8).sp,
            color = Color.White,
            modifier = Modifier.clickable(
                interactionSource = remember { MutableInteractionSource() },
                indication = null,
                onClick = {
                    try {
                        ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://t.me/netanetbaza")))
                    } catch (_: Exception) {
                    }
                }
            )
        )

        Spacer(modifier = Modifier.height(10.dp))

        Text(
            text = "Choose language",
            fontFamily = OutfitFont,
            fontSize = 14.sp,
            color = Color.White.copy(alpha = 0.48f),
            letterSpacing = 0.3.sp
        )

        Spacer(modifier = Modifier.height(18.dp))

        Box(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth()
                .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                .drawWithContent {
                    drawContent()
                    drawRect(
                        brush = Brush.verticalGradient(
                            0f to Color.Transparent,
                            0.06f to Color.Black,
                            0.92f to Color.Black,
                            1f to Color.Transparent
                        ),
                        blendMode = BlendMode.DstIn
                    )
                }
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(vertical = 18.dp),
                verticalArrangement = Arrangement.spacedBy(2.dp),
                horizontalAlignment = Alignment.CenterHorizontally
            ) {
                items(AppLanguages.all, key = { it.code }) { lang ->
                    val isSelected = lang.code == selectedCode
                    val isSystemRecommended = lang.code == systemCode && lang.code != "en"

                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable(
                                interactionSource = remember { MutableInteractionSource() },
                                indication = null,
                                onClick = { onSelect(lang.code) }
                            )
                            .padding(vertical = 12.dp),
                        horizontalArrangement = Arrangement.Center,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            text = lang.nativeName,
                            fontFamily = OutfitFont,
                            fontSize = if (isSelected) 22.sp else 18.sp,
                            fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Normal,
                            color = if (isSelected) Color.White else Color.White.copy(alpha = 0.36f)
                        )
                        if (isSystemRecommended) {
                            Text(
                                text = "  ·  ${lang.recommendedLabel}",
                                fontSize = 12.sp,
                                color = if (isSelected) Color.White.copy(alpha = 0.65f) else Color.White.copy(alpha = 0.28f)
                            )
                        }
                    }
                }
            }
        }

        Spacer(modifier = Modifier.height(14.dp))

        Surface(
            modifier = Modifier
                .fillMaxWidth()
                .padding(bottom = 20.dp)
                .heightIn(min = 52.dp)
                .clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = onContinue
                ),
            shape = RoundedCornerShape(999.dp),
            color = Color.White
        ) {
            Box(
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 14.dp),
                contentAlignment = Alignment.Center
            ) {
                Text(
                    text = continueLabel,
                    fontFamily = OutfitFont,
                    fontSize = 17.sp,
                    fontWeight = FontWeight.SemiBold,
                    letterSpacing = (-0.1).sp,
                    color = Color.Black,
                    textAlign = TextAlign.Center
                )
            }
        }
    }
}

@Composable
private fun PurposeStep(
    lang: LanguagePack,
    onBack: () -> Unit,
    onConfirm: () -> Unit
) {
    val direction = if (lang.isRtl) LayoutDirection.Rtl else LayoutDirection.Ltr
    CompositionLocalProvider(LocalLayoutDirection provides direction) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(horizontal = 32.dp),
            horizontalAlignment = Alignment.CenterHorizontally
        ) {
            Spacer(modifier = Modifier.height(28.dp))

            val ctx = LocalContext.current
            Text(
                text = "Netanet",
                fontFamily = OutfitFont,
                fontSize = 36.sp,
                fontWeight = FontWeight.SemiBold,
                letterSpacing = (-0.8).sp,
                color = Color.White,
                modifier = Modifier.clickable(
                    interactionSource = remember { MutableInteractionSource() },
                    indication = null,
                    onClick = {
                        try {
                            ctx.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse("https://t.me/netanetbaza")))
                        } catch (_: Exception) {
                        }
                    }
                )
            )

            Spacer(modifier = Modifier.height(10.dp))

            // Scrollable middle section guarantees the "Got it" button stays pinned and visible
            // on small screens and large system font/display scales.
            Box(
                modifier = Modifier
                    .weight(1f)
                    .fillMaxWidth()
                    .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
                    .drawWithContent {
                        drawContent()
                        drawRect(
                            brush = Brush.verticalGradient(
                                0f to Color.Transparent,
                                0.04f to Color.Black,
                                0.94f to Color.Black,
                                1f to Color.Transparent
                            ),
                            blendMode = BlendMode.DstIn
                        )
                    }
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxSize()
                        .verticalScroll(rememberScrollState())
                        .padding(vertical = 12.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                    verticalArrangement = Arrangement.Center
                ) {
                    Image(
                        painter = painterResource(id = lang.symbolRes),
                        contentDescription = lang.nativeName,
                        contentScale = ContentScale.Fit,
                        modifier = Modifier
                            .fillMaxWidth(0.72f)
                            .heightIn(min = 120.dp, max = 256.dp)
                    )

                    Spacer(modifier = Modifier.height(18.dp))

                    Text(
                        text = lang.purposeTitle,
                        fontFamily = OutfitFont,
                        fontSize = 22.sp,
                        fontWeight = FontWeight.SemiBold,
                        letterSpacing = (-0.3).sp,
                        color = Color.White,
                        textAlign = TextAlign.Center
                    )

                    Spacer(modifier = Modifier.height(12.dp))

                    Text(
                        text = lang.purposeBody,
                        fontSize = 14.5.sp,
                        lineHeight = 22.sp,
                        color = Color.White.copy(alpha = 0.68f),
                        textAlign = TextAlign.Center
                    )
                }
            }

            Spacer(modifier = Modifier.height(14.dp))

            Surface(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(bottom = 20.dp)
                    .heightIn(min = 52.dp)
                    .clickable(
                        interactionSource = remember { MutableInteractionSource() },
                        indication = null,
                        onClick = onConfirm
                    ),
                shape = RoundedCornerShape(999.dp),
                color = Color.White
            ) {
                Box(
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 14.dp),
                    contentAlignment = Alignment.Center
                ) {
                    Text(
                        text = lang.understoodLabel,
                        fontFamily = OutfitFont,
                        fontSize = 17.sp,
                        fontWeight = FontWeight.SemiBold,
                        letterSpacing = (-0.1).sp,
                        color = Color.Black,
                        textAlign = TextAlign.Center
                    )
                }
            }
        }
    }
}
