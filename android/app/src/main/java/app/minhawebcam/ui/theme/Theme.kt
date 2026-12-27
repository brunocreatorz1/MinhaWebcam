package app.minhawebcam.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

/** Cores fixas: app de camera e sempre escuro, igual em todo aparelho. */
private val Cores = darkColorScheme(
    primary = Color(0xFF8AB4F8),
    onPrimary = Color(0xFF0B1F3A),
    background = Color(0xFF0F1115),
    surface = Color(0xFF0F1115),
    surfaceContainerHighest = Color(0xFF1C2028),
)

@Composable
fun MinhaWebcamTheme(content: @Composable () -> Unit) {
    MaterialTheme(
        colorScheme = Cores,
        typography = Typography,
        content = content,
    )
}
