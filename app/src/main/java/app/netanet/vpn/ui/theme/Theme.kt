package app.netanet.vpn.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import app.netanet.vpn.R

object NetanetColors {
    val Black = Color(0xFF000000)
    val Surface = Color(0xFF101010)
    val SurfaceElevated = Color(0xFF181818)
    val TerminalBg = Color(0xFF060606)
    val Border = Color(0xFF232323)
    val BorderStrong = Color(0xFF343434)

    val White = Color(0xFFFFFFFF)
    val TextPrimary = Color(0xFFFFFFFF)
    val TextSecondary = Color(0xFFA0A0A0)
    val TextMuted = Color(0xFF666666)
}

val OutfitFont = FontFamily(
    Font(R.font.outfit_semibold, FontWeight.Normal),
    Font(R.font.outfit_semibold, FontWeight.Medium),
    Font(R.font.outfit_semibold, FontWeight.SemiBold),
    Font(R.font.outfit_semibold, FontWeight.Bold)
)

private val NetanetMonoDarkScheme = darkColorScheme(
    primary = NetanetColors.White,
    onPrimary = NetanetColors.Black,
    secondary = NetanetColors.TextSecondary,
    onSecondary = NetanetColors.Black,
    background = NetanetColors.Black,
    onBackground = NetanetColors.White,
    surface = NetanetColors.Surface,
    onSurface = NetanetColors.White,
    surfaceVariant = NetanetColors.SurfaceElevated,
    onSurfaceVariant = NetanetColors.TextSecondary,
    outline = NetanetColors.Border,
    error = NetanetColors.White,
    onError = NetanetColors.Black
)

private val NetanetTypography = Typography(
    headlineLarge = TextStyle(
        fontFamily = OutfitFont,
        fontSize = 32.sp,
        fontWeight = FontWeight.SemiBold,
        letterSpacing = (-0.5).sp,
        color = NetanetColors.TextPrimary
    ),
    titleLarge = TextStyle(
        fontFamily = OutfitFont,
        fontSize = 22.sp,
        fontWeight = FontWeight.SemiBold,
        color = NetanetColors.TextPrimary
    ),
    titleMedium = TextStyle(
        fontFamily = OutfitFont,
        fontSize = 16.sp,
        fontWeight = FontWeight.Medium,
        color = NetanetColors.TextPrimary
    ),
    bodyMedium = TextStyle(
        fontSize = 13.sp,
        fontWeight = FontWeight.Normal,
        color = NetanetColors.TextSecondary
    ),
    bodySmall = TextStyle(
        fontSize = 11.sp,
        fontFamily = FontFamily.Monospace,
        color = NetanetColors.TextSecondary
    )
)

@Composable
fun NetanetTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = NetanetMonoDarkScheme,
        typography = NetanetTypography,
        content = content
    )
}
