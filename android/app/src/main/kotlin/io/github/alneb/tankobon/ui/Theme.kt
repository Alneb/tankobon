package io.github.alneb.tankobon.ui

import androidx.compose.foundation.LocalOverscrollFactory
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalRippleConfiguration
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.alneb.tankobon.Eink
import io.github.alneb.tankobon.R

/** The web UI's colours (web/src/tokens.css), and e-ink's: black on white, where a pale line does not show. */
class Colours(
  val dark: Boolean,
  val page: Color,
  val panel: Color,
  val ink: Color,
  val muted: Color,
  val faint: Color,
  val rule: Color,
  val soft: Color,
  val accent: Color,
  val onAccent: Color,
  val ok: Color,
  val warn: Color,
  val bad: Color,
  val line: Dp = 1.dp,
)

private val LIGHT = Colours(
  false, Color(0xfff4f4f2), Color.White, Color(0xff18181b), Color(0xff55555b), Color(0xff6f6f75), Color(0xff18181b), Color(0xffe8e8e6),
  Color(0xff2b4c7e), Color.White, Color(0xff2f7d4f), Color(0xff8a5a0c), Color(0xffb3412e),
)
private val DARK = Colours(
  true, Color(0xff0b0d10), Color(0xff101216), Color(0xfff0f2f5), Color(0xff9aa1ad), Color(0xff858c99), Color(0xff2a2e36), Color(0xff1f232a),
  Color(0xff8aa4ff), Color(0xff0b0d12), Color(0xff86d1a0), Color(0xffe7b07a), Color(0xfff08a78),
)

// The status colours stay, dark enough for a colour panel's pale filter and still black on a grey one.
private val EINK = Colours(
  false, Color.White, Color.White, Color.Black, Color(0xff333333), Color(0xff4a4a4a), Color.Black, Color(0xff8a8a8a),
  Color.Black, Color.White, Color(0xff0b5a2a), Color(0xff6b4200), Color(0xff8f1d0c), 1.5.dp,
)

val LocalColours = staticCompositionLocalOf { LIGHT }
val colours @Composable get() = LocalColours.current

val Sans = FontFamily(
  Font(R.font.plex_sans), Font(R.font.plex_sans_medium, FontWeight.Medium), Font(R.font.plex_sans_semibold, FontWeight.SemiBold),
)
val Mono = FontFamily(Font(R.font.plex_mono), Font(R.font.plex_mono_medium, FontWeight.Medium))

/** Everything is this much larger on e-ink, where thin and small fades. */
private const val EINK_SCALE = 1.12f

@Composable
fun Look(theme: String, content: @Composable () -> Unit) {
  val eink = Eink.on
  val c = when {
    eink -> EINK
    theme == "dark" || (theme != "light" && isSystemInDarkTheme()) -> DARK
    else -> LIGHT
  }
  val scheme = (if (c.dark) darkColorScheme() else lightColorScheme()).copy(
    primary = c.accent, onPrimary = c.onAccent, secondary = c.accent, onSecondary = c.onAccent, tertiary = c.accent,
    primaryContainer = c.accent, onPrimaryContainer = c.onAccent, secondaryContainer = c.accent, onSecondaryContainer = c.onAccent,
    background = c.page, onBackground = c.ink, surface = c.panel, onSurface = c.ink, surfaceVariant = c.soft, onSurfaceVariant = c.muted,
    surfaceContainerLowest = c.panel, surfaceContainerLow = c.panel, surfaceContainer = c.panel, surfaceContainerHigh = c.panel,
    surfaceContainerHighest = c.soft, outline = c.faint, outlineVariant = c.soft, error = c.bad, surfaceTint = c.panel,
  )
  fun t(size: Int, weight: FontWeight = if (eink) FontWeight.Medium else FontWeight.Normal) =
    TextStyle(fontFamily = Sans, fontSize = size.sp, lineHeight = (size * 1.4).sp, fontWeight = weight)
  val type = Typography(
    displayLarge = t(40), displayMedium = t(34), displaySmall = t(28), headlineLarge = t(26), headlineMedium = t(24), headlineSmall = t(22),
    titleLarge = t(20, FontWeight.SemiBold), titleMedium = t(16, FontWeight.Medium), titleSmall = t(14, FontWeight.Medium),
    bodyLarge = t(16), bodyMedium = t(14), bodySmall = t(13), labelLarge = t(14, FontWeight.Medium), labelMedium = t(12), labelSmall = t(11),
  )
  val r = RoundedCornerShape(4.dp)
  val density = LocalDensity.current
  val ripple = LocalRippleConfiguration.current
  val overscroll = LocalOverscrollFactory.current
  MaterialTheme(scheme, shapes = Shapes(r, r, r, RoundedCornerShape(8.dp), RoundedCornerShape(8.dp)), typography = type) {
    // One call for both: another would begin the screens anew when e-ink is switched on.
    val told = buildList {
      add(LocalColours provides c)
      add(LocalDensity provides if (eink) Density(density.density * EINK_SCALE, density.fontScale) else density)
      // Whatever moves or fades is drawn many times, each leaving a ghost.
      add(LocalRippleConfiguration provides if (eink) null else ripple)
      add(LocalOverscrollFactory provides if (eink) null else overscroll)
    }
    CompositionLocalProvider(*told.toTypedArray(), content = content)
  }
}
