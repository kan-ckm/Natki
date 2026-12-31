package app.natki.mobile.ui.theme

import android.provider.Settings
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.tween
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import app.natki.mobile.core.CoverPalette
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.i18n.LocalNatkiStrings
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.i18n.stringsFor

object NatkiMotion {
    val IosEasing = CubicBezierEasing(0.32f, 0.72f, 0f, 1f)
    const val MICRO_MS = 160
    const val TOGGLE_MS = 260
    const val SHEET_OPEN_MS = 340
    const val SHEET_CLOSE_MS = 240
    const val TOAST_OPEN_MS = 300
    const val TOAST_CLOSE_MS = 220
    const val COVER_FADE_MS = 450
}

/**
 * Natki Design Language v2 3-voice typography:
 * - display: tight-tracked bold titles, shelf headings, and focus clock
 * - body: default Compose sans-serif optimized for Vietnamese diacritics
 * - mono: tabular technical metrics, indices, badges, durations, and offsets
 */
object NatkiTypography {
    val tabular: TextStyle = TextStyle(fontFeatureSettings = "tnum")

    fun display(sizeSp: Float, color: Color, weight: FontWeight = FontWeight.Bold): TextStyle =
        TextStyle(
            color = color,
            fontSize = sizeSp.sp,
            fontWeight = weight,
            letterSpacing = (-sizeSp * 0.032f).sp,
            lineHeight = (sizeSp * 1.12f).sp,
        )

    fun mono(sizeSp: Float, color: Color, weight: FontWeight = FontWeight.Medium): TextStyle =
        TextStyle(
            color = color,
            fontSize = sizeSp.sp,
            fontFamily = FontFamily.Monospace,
            fontWeight = weight,
            fontFeatureSettings = "tnum",
        )
}

@Immutable
data class NatkiColorScheme(
    val canvas: Color = Color(0xFF0A0A0C),
    val surface: Color = Color(0xFF131317),
    val surfaceHover: Color = Color(0xFF1C1C22),
    val surfaceTint: Color = Color(0xFF0A0A0C),
    val glassTint: Color = Color(0xCC1B1B21),
    val glassElevated: Color = Color(0xE622222A),
    val pillActive: Color = Color(0x1FFFFFFF),
    val accent: Color = Color(0xFFFFFFFF),
    val accentInk: Color = Color(0xFF0A0A0C),
    val textPrimary: Color = Color(0xFFF5F5F7),
    val textSecondary: Color = Color(0xFFA1A1AA),
    // white@0.52 meets WCAG AA contrast (>= 5.5:1 on surface)
    val textTertiary: Color = Color(0x85FFFFFF),
    val borderSubtle: Color = Color(0x1AFFFFFF),
    val borderGlass: Color = Color(0x29FFFFFF),
    val errorSurface: Color = Color(0xFF23181A),
    val errorText: Color = Color(0xFFFF453A),
    val warnText: Color = Color(0xFFFF9F0A),
    val artworkScrim: Color = Color(0xFF000000),
)

val MonochromeDarkScheme = NatkiColorScheme()

val LocalNatkiColors = compositionLocalOf { MonochromeDarkScheme }
val LocalReduceMotion = compositionLocalOf { false }

object NatkiTheme {
    val colors: NatkiColorScheme
        @Composable
        @ReadOnlyComposable
        get() = LocalNatkiColors.current

    val reduceMotion: Boolean
        @Composable
        @ReadOnlyComposable
        get() = LocalReduceMotion.current

    val strings: NatkiStrings
        @Composable
        @ReadOnlyComposable
        get() = LocalNatkiStrings.current
}

/**
 * Legacy alias kept during beta-0.6 migration so helper files resolve cleanly
 * against the Monochrome palette tokens without stray hardcoded colors.
 */
object NatkiColors {
    val Canvas = MonochromeDarkScheme.canvas
    val Surface = MonochromeDarkScheme.surface
    val Glass = MonochromeDarkScheme.glassTint
    val GlassElevated = MonochromeDarkScheme.glassElevated
    val Border = MonochromeDarkScheme.borderSubtle
    val BorderStrong = MonochromeDarkScheme.borderGlass
    val Primary = MonochromeDarkScheme.accent
    val OnPrimary = MonochromeDarkScheme.accentInk
    val TextPrimary = MonochromeDarkScheme.textPrimary
    val TextSecondary = MonochromeDarkScheme.textSecondary
    val TextMuted = MonochromeDarkScheme.textTertiary
    val ErrorSurface = MonochromeDarkScheme.errorSurface
    val ErrorText = MonochromeDarkScheme.errorText
}

/** The colour a page can take from a cover, whether or not controls are tinted with it. */
fun coverColor(palette: CoverPalette): Color = rgbToColor(palette.accentRgb)

private fun rgbToColor(rgb: Int): Color = Color(0xFF000000.toInt() or (rgb and 0x00FFFFFF))

@Composable
private fun rememberSystemReduceMotion(): Boolean {
    val context = LocalContext.current
    return remember(context) {
        runCatching {
            val scale = Settings.Global.getFloat(
                context.contentResolver,
                Settings.Global.ANIMATOR_DURATION_SCALE,
                1f,
            )
            scale == 0f
        }.getOrDefault(false)
    }
}

@Composable
fun NatkiTheme(
    coverPalette: CoverPalette? = null,
    reduceMotion: Boolean = false,
    language: AppLanguage = AppLanguage.EN,
    content: @Composable () -> Unit,
) {
    val systemReduceMotion = rememberSystemReduceMotion()
    val effectiveReduceMotion = reduceMotion || systemReduceMotion
    val colorAnimMs = if (effectiveReduceMotion) 0 else NatkiMotion.COVER_FADE_MS

    val targetAccent = coverPalette?.let { rgbToColor(it.accentRgb) } ?: MonochromeDarkScheme.accent
    val targetAccentInk = coverPalette?.let { rgbToColor(it.accentInkRgb) } ?: MonochromeDarkScheme.accentInk
    val targetSurfaceTint = coverPalette?.let { rgbToColor(it.surfaceTintRgb) } ?: MonochromeDarkScheme.canvas
    val targetPillActive = coverPalette?.let {
        rgbToColor(it.accentRgb).copy(alpha = 0.22f)
    } ?: MonochromeDarkScheme.pillActive

    val accent by animateColorAsState(
        targetValue = targetAccent,
        animationSpec = tween(durationMillis = colorAnimMs, easing = NatkiMotion.IosEasing),
        label = "natkiAccent",
    )
    val accentInk by animateColorAsState(
        targetValue = targetAccentInk,
        animationSpec = tween(durationMillis = colorAnimMs, easing = NatkiMotion.IosEasing),
        label = "natkiAccentInk",
    )
    val surfaceTint by animateColorAsState(
        targetValue = targetSurfaceTint,
        animationSpec = tween(durationMillis = colorAnimMs, easing = NatkiMotion.IosEasing),
        label = "natkiSurfaceTint",
    )
    val pillActive by animateColorAsState(
        targetValue = targetPillActive,
        animationSpec = tween(durationMillis = colorAnimMs, easing = NatkiMotion.IosEasing),
        label = "natkiPillActive",
    )

    val scheme = remember(accent, accentInk, surfaceTint, pillActive) {
        MonochromeDarkScheme.copy(
            accent = accent,
            accentInk = accentInk,
            surfaceTint = surfaceTint,
            pillActive = pillActive,
        )
    }
    val materialScheme = remember(scheme) {
        darkColorScheme(
            primary = scheme.accent,
            onPrimary = scheme.accentInk,
            background = scheme.canvas,
            onBackground = scheme.textPrimary,
            surface = scheme.surface,
            onSurface = scheme.textPrimary,
            surfaceVariant = scheme.surfaceHover,
            onSurfaceVariant = scheme.textSecondary,
            outline = scheme.borderSubtle,
            error = scheme.errorText,
            onError = scheme.accentInk,
        )
    }
    val localizedStrings = remember(language) { stringsFor(language) }

    CompositionLocalProvider(
        LocalNatkiColors provides scheme,
        LocalReduceMotion provides effectiveReduceMotion,
        LocalNatkiStrings provides localizedStrings,
    ) {
        MaterialTheme(
            colorScheme = materialScheme,
            content = content,
        )
    }
}
