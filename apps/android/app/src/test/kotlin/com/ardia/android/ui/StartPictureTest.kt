package com.ardia.android.ui

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.unit.dp
import com.ardia.android.theme.ArdiaRustTheme
import com.ardia.android.theme.ThemeChoice
import com.ardia.android.theme.accentOf
import com.ardia.android.theme.classicScheme
import com.ardia.android.theme.onFrost
import com.ardia.android.theme.schemeFor
import com.ardia.design.LookRgb
import com.ardia.design.ProfileLook
import com.ardia.mobile.BackgroundGlaze
import com.ardia.mobile.BackgroundKind
import com.ardia.mobile.BackgroundPixels
import com.ardia.mobile.NewTabBackground
import java.time.Duration
import kotlinx.coroutines.Dispatchers
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w400dp-h800dp-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StartPictureTest {
    @get:Rule
    val frames = ComposeFrames()

    private val activity = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()

    private fun Color.rgb() = LookRgb(red.toDouble(), green.toDouble(), blue.toDouble())

    private fun contrast(ink: Color, behind: Color) = ink.compositeOver(behind).rgb().contrast(behind.rgb())

    private fun BackgroundPixels.colors() = bytes.asList().chunked(4) { (red, green, blue) -> Color(red.toUByte().toInt(), green.toUByte().toInt(), blue.toUByte().toInt()) }.distinct()

    private fun schemes(dark: Boolean): List<Pair<String, ColorScheme>> = ProfileLook.Preset.entries.flatMap { preset ->
        val look = ProfileLook.of(preset)
        listOf(
            "classic ${preset.key}" to classicScheme(accentOf(null, look, dark), look, dark),
            "material ${preset.key}" to schemeFor(activity, ThemeChoice(preset.key, false, "system"), dark),
        )
    }

    private fun look(background: NewTabBackground, dark: Boolean, scheme: ColorScheme) = BackgroundLook(
        background,
        width = 400f,
        height = 800f,
        scale = 2f,
        glaze = BackgroundGlaze(dark, scheme.surfaceContainerLow.rgbHex(), listOf(scheme.surface.rgbHex(), scheme.surfaceContainerLow.rgbHex()), 24f),
    )

    @Test
    fun sixteenBackgroundsHalfOfThemAnimated() {
        assertEquals(16, NewTabBackgrounds.all.map { it.id }.distinct().size)
        assertEquals(8, NewTabBackgrounds.all.count { it.kind == BackgroundKind.ANIMATED })
    }

    @Test
    fun textStaysReadableOnTheGlassOverEveryBackground() {
        for (dark in listOf(false, true)) {
            for ((name, scheme) in schemes(dark)) {
                val inks = scheme.onFrost(dark)
                for (background in NewTabBackgrounds.all) {
                    val look = look(background, dark, scheme)
                    val moments = if (background.kind == BackgroundKind.ANIMATED) listOf(0.0, 24.0, 61.0) else listOf(NewTabBackgrounds.STILL)
                    for (seconds in moments) {
                        val panel = checkNotNull(coreScenes.draw(background.id, look.frame(seconds, 32), look.glaze)?.surfaces).panel.colors()
                        for (behind in panel + panel.map { inks.surfaceContainerHigh.compositeOver(it) }) {
                            for (ink in listOf(inks.onSurface, inks.onSurfaceVariant, inks.primary)) {
                                val ratio = contrast(ink, behind)
                                assertTrue("$name over ${background.id} at $seconds, dark=$dark: $ratio", ratio >= 4.5)
                            }
                        }
                    }
                }
            }
        }
    }

    private fun drawn(content: @Composable () -> Unit): Bitmap {
        activity.setContent(content = content)
        repeat(3) { shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(100)) }
        val view = activity.findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
        return Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888).also { view.draw(Canvas(it)) }
    }

    @Test
    fun thePictureEndsAtAnEdgeAboveTheButtons() {
        val background = NewTabBackgrounds.all.single { it.id == "glacier" }
        val painter = BackgroundPainter(drawing = Dispatchers.Unconfined)
        val picture = drawn {
            ArdiaRustTheme(ThemeChoice("rose", false, "light", material = false)) {
                StartPicturePage(look(background, false, MaterialTheme.colorScheme), painter, moving = false, strip = 100.dp)
            }
        }
        fun at(y: Int) = Color(picture.getPixel(400, y * 2)).rgb()
        fun gap(a: LookRgb, b: LookRgb) = maxOf(kotlin.math.abs(a.red - b.red), kotlin.math.abs(a.green - b.green), kotlin.math.abs(a.blue - b.blue))
        assertTrue("picture ${at(690)} strip ${at(712)}", gap(at(690), at(712)) > 0.04)
        assertTrue("the strip stays calm", gap(at(712), at(790)) < 0.25)
        assertNotEquals(at(100), at(600))
    }
}
