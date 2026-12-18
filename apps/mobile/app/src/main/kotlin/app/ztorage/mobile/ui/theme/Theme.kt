package app.ztorage.mobile.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import app.ztorage.mobile.R

val Primary = Color(0xFF13ABF6)
val FolderBlue = Color(0xFF2D8AE6)
val Lime = Color(0xFFE6FF3D)

val PlusJakarta = FontFamily(
    Font(R.font.plus_jakarta_sans_regular, FontWeight.Normal),
    Font(R.font.plus_jakarta_sans_semibold, FontWeight.SemiBold),
    Font(R.font.plus_jakarta_sans_semibold, FontWeight.Bold),
)

private val Light = lightColorScheme(
    primary = Primary,
    background = Color.White,
    surface = Color.White,
    surfaceVariant = Color(0xFFF4F6F8),
    onBackground = Color(0xFF0E1116),
    onSurface = Color(0xFF0E1116),
    onSurfaceVariant = Color(0xFF8A929C),
    outlineVariant = Color(0xFFEBEEF1),
)

private val Dark = darkColorScheme(
    primary = Primary,
    background = Color(0xFF0E1116),
    surface = Color(0xFF161A20),
    surfaceVariant = Color(0xFF1E232B),
    onBackground = Color(0xFFF2F4F7),
    onSurface = Color(0xFFF2F4F7),
    onSurfaceVariant = Color(0xFF8D96A2),
    outlineVariant = Color(0xFF262C35),
)

private fun style(size: Int, weight: FontWeight = FontWeight.Normal) =
    TextStyle(fontFamily = PlusJakarta, fontSize = size.sp, fontWeight = weight, lineHeight = (size + 6).sp)

private val ZTypography = Typography(
    headlineMedium = style(22, FontWeight.SemiBold),
    titleLarge = style(20, FontWeight.SemiBold),
    titleMedium = style(16, FontWeight.SemiBold),
    bodyLarge = style(15),
    bodyMedium = style(13),
    bodySmall = style(11),
    labelLarge = style(13, FontWeight.SemiBold),
    labelMedium = style(12, FontWeight.SemiBold),
)

@Composable
fun ZtorageTheme(dark: Boolean = isSystemInDarkTheme(), content: @Composable () -> Unit) {
    val colors = if (dark) Dark else Light
    // no Surface at the root, so give text and icons the theme's content colour (the default is black)
    MaterialTheme(colorScheme = colors, typography = ZTypography) {
        CompositionLocalProvider(LocalContentColor provides colors.onBackground, content = content)
    }
}
