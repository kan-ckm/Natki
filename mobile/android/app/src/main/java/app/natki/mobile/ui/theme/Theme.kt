package app.natki.mobile.ui.theme

import android.provider.Settings
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.FiniteAnimationSpec
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.LocalIndication
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.Typography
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
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.sp
import app.natki.mobile.R
import app.natki.mobile.core.CoverPalette
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.i18n.LocalNatkiStrings
import app.natki.mobile.i18n.NatkiStrings
import app.natki.mobile.i18n.stringsFor
import app.natki.mobile.ui.components.PressWash

object NatkiMotion {
    val IosEasing = CubicBezierEasing(0.32f, 0.72f, 0f, 1f)
    const val MICRO_MS = 130
    const val TOGGLE_MS = 170
    const val COVER_FADE_MS = 380

    /** A picture that had to be loaded. Any longer and a list of covers seems slow however fast it came. */
    const val PICTURE_MS = 150

    /**
     * Whatever opens and closes moves like the desktop's island, only slower: here it crosses the whole screen,
     * and takes about as long as the big player does there.
     */
    fun <T> open(threshold: T? = null) = spring(0.9f, 275f, threshold)
    fun <T> close(threshold: T? = null) = spring(0.96f, 440f, threshold)

    /** Room made for a line or two. */
    fun <T> makeRoom(threshold: T? = null) = spring(0.92f, 390f, threshold)
    fun <T> giveBackRoom(threshold: T? = null) = spring(1f, 570f, threshold)

    /** One text gives way before the next one comes, two on top of each other can't be read. They meet where both are faint, or the page would blink. */
    fun textIn(): EnterTransition = fadeIn(tween(130, delayMillis = 20))
    fun textOut(): ExitTransition = fadeOut(gone())

    /** Something that leaves without going anywhere. */
    fun gone(): FiniteAnimationSpec<Float> = tween(80)

    /** From 0 to 1 while [at] goes from [start] to [end], without a kink at either end. */
    fun ease(at: Float, start: Float, end: Float): Float {
        val t = ((at - start) / (end - start)).coerceIn(0f, 1f)
        return t * t * (3f - 2f * t)
    }
}

/** The desktop app's font. It has no regular weight there either, lighter text is only a dimmer colour. */
private val Inter = FontFamily(Font(R.font.inter_semibold, FontWeight.SemiBold), Font(R.font.inter_bold, FontWeight.Bold))

/** Material's own spacing and line heights are made for Roboto and leave small text far apart. */
private val MaterialType = Typography().run {
    fun TextStyle.inter() = copy(fontFamily = Inter, letterSpacing = 0.sp, lineHeight = TextUnit.Unspecified)
    copy(
        titleLarge = titleLarge.inter(),
        titleMedium = titleMedium.inter(),
        bodyLarge = bodyLarge.inter(),
        bodyMedium = bodyMedium.inter(),
        bodySmall = bodySmall.inter(),
        labelLarge = labelLarge.inter(),
        labelMedium = labelMedium.inter(),
        labelSmall = labelSmall.inter(),
    )
}

/**
 * Natki Design Language v2 3-voice typography:
 * - display: tight-tracked bold titles, shelf headings, and focus clock
 * - body: Inter SemiBold, what every Text gets without asking
 * - mono: tabular technical metrics, indices, badges, durations, and offsets
 */
object NatkiTypography {
    val tabular: TextStyle = TextStyle(fontFeatureSettings = "tnum")

    fun display(sizeSp: Float, color: Color, weight: FontWeight = FontWeight.Bold): TextStyle =
        TextStyle(
            color = color,
            fontSize = sizeSp.sp,
            fontFamily = Inter,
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

/** The desktop app's Monochrome look, the same numbers as Palette::MONOCHROME in native/src/theme.rs. */
@Immutable
data class NatkiColorScheme(
    val canvas: Color = Color(0xFF000000),
    val panel: Color = Color(0xFF101012),
    val surface: Color = Color(0xFF18181B),
    val surfaceHover: Color = Color(0xFF28282E),
    val glassTint: Color = Color(0xCC101012),
    val glassElevated: Color = Color(0xF018181B),
    /** Over a real blur. Thinner than the desktop's 0.80: a phone's glass is small, and looked solid. White text still reads on a white cover. */
    val glassThin: Color = Color(0xAD101012),
    /** A card on glass: light laid over it, a solid one would hide the glass again. */
    val onGlass: Color = Color(0x12FFFFFF),
    val pillActive: Color = Color(0xFF2E2E32),
    val accent: Color = Color(0xFFE4E4E7),
    val accentInk: Color = Color(0xFF09090B),
    val textPrimary: Color = Color(0xFFFFFFFF),
    val textSecondary: Color = Color(0xADFFFFFF),
    // white@0.52 meets WCAG AA contrast (>= 5.5:1 on surface)
    val textTertiary: Color = Color(0x85FFFFFF),
    val borderSubtle: Color = Color(0x0FFFFFFF),
    val borderGlass: Color = Color(0x14FFFFFF),
    val errorSurface: Color = Color(0x24FF5959),
    val errorText: Color = Color(0xFFFF453A),
    val warnText: Color = Color(0xFFFF9F0A),
    val artworkScrim: Color = Color(0xFF000000),
    // planet::GLOW, the light around the planet when the app opens
    val planetGlow: Color = Color(0xFFB04CA8),
)

val MonochromeDarkScheme = NatkiColorScheme()

val LocalNatkiColors = compositionLocalOf { MonochromeDarkScheme }
val LocalReduceMotion = compositionLocalOf { false }
val LocalGlass = compositionLocalOf { true }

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
    glass: Boolean = true,
    language: AppLanguage = AppLanguage.EN,
    content: @Composable () -> Unit,
) {
    val systemReduceMotion = rememberSystemReduceMotion()
    val effectiveReduceMotion = reduceMotion || systemReduceMotion
    val colorAnimMs = if (effectiveReduceMotion) 0 else NatkiMotion.COVER_FADE_MS

    val targetAccent = coverPalette?.let { rgbToColor(it.accentRgb) } ?: MonochromeDarkScheme.accent
    val targetAccentInk = coverPalette?.let { rgbToColor(it.accentInkRgb) } ?: MonochromeDarkScheme.accentInk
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
    val pillActive by animateColorAsState(
        targetValue = targetPillActive,
        animationSpec = tween(durationMillis = colorAnimMs, easing = NatkiMotion.IosEasing),
        label = "natkiPillActive",
    )

    val scheme = remember(accent, accentInk, pillActive) {
        MonochromeDarkScheme.copy(
            accent = accent,
            accentInk = accentInk,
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
        LocalGlass provides glass,
        LocalNatkiStrings provides localizedStrings,
    ) {
        MaterialTheme(
            colorScheme = materialScheme,
            typography = MaterialType,
        ) { CompositionLocalProvider(LocalIndication provides PressWash, content = content) }
    }
}
