package com.ardia.android.ui

import android.graphics.Bitmap
import android.os.SystemClock
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import com.ardia.mobile.BackgroundFrame
import com.ardia.mobile.BackgroundGlaze
import com.ardia.mobile.BackgroundKind
import com.ardia.mobile.BackgroundPixels
import com.ardia.mobile.BackgroundScene
import com.ardia.mobile.NewTabBackground
import com.ardia.mobile.PixelOrder
import com.ardia.mobile.backgroundForSpace
import com.ardia.mobile.backgroundScene
import com.ardia.mobile.newTabBackgrounds
import java.nio.ByteBuffer
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext

internal object NewTabBackgrounds {
    const val STILL = 24.0

    val all: List<NewTabBackground> by lazy { runCatching { newTabBackgrounds() }.getOrDefault(emptyList()) }

    fun chosen(choices: String?, space: String?): NewTabBackground? {
        if (choices == null) return null
        val id = runCatching { backgroundForSpace(choices, space) }.getOrNull() ?: return null
        return all.firstOrNull { it.id == id }
    }
}

internal data class BackgroundLook(
    val background: NewTabBackground,
    val width: Float,
    val height: Float,
    val scale: Float,
    val glaze: BackgroundGlaze,
) {
    fun frame(seconds: Double, longestSide: Int? = null) = BackgroundFrame(width, height, scale, seconds, longestSide?.toUInt())
}

internal data class BackgroundMotion(
    val isVisible: Boolean,
    val isActive: Boolean,
    val reducesMotion: Boolean,
    val savesPower: Boolean,
) {
    val runs: Boolean get() = isVisible && isActive && !reducesMotion && !savesPower
}

internal class BackgroundClock(seconds: Double) {
    var seconds = seconds
        private set
    private var last: Long? = null

    fun advance(now: Long) {
        last?.let { seconds += (now - it).coerceIn(0L, LONGEST_STEP) / 1_000.0 }
        last = now
    }

    fun rest() {
        last = null
    }

    private companion object {
        const val LONGEST_STEP = 100L
    }
}

internal class BackgroundSheets(
    val picture: ImageBitmap,
    val panel: ImageBitmap?,
    val ground: ImageBitmap?,
    val shade: ImageBitmap?,
) {
    fun over(earlier: BackgroundSheets?) = BackgroundSheets(
        picture,
        panel ?: earlier?.panel,
        ground ?: earlier?.ground,
        shade ?: earlier?.shade,
    )
}

internal fun BackgroundPixels.image(): ImageBitmap =
    Bitmap.createBitmap(width.toInt(), height.toInt(), Bitmap.Config.ARGB_8888)
        .apply {
            copyPixelsFromBuffer(ByteBuffer.wrap(bytes))
            prepareToDraw()
        }
        .asImageBitmap()

internal fun interface BackgroundScenes {
    fun draw(id: String, frame: BackgroundFrame, glaze: BackgroundGlaze?): BackgroundScene?
}

internal val coreScenes = BackgroundScenes { id, frame, glaze -> runCatching { backgroundScene(id, frame, glaze, PixelOrder.RGBA) }.getOrNull() }

internal class BackgroundPainter(
    private val scenes: BackgroundScenes = coreScenes,
    private val drawing: CoroutineDispatcher = Dispatchers.Default,
    private val now: () -> Long = SystemClock::uptimeMillis,
) {
    var sheets by mutableStateOf<BackgroundSheets?>(null)
        private set
    private var shown: BackgroundLook? = null

    fun prepare(look: BackgroundLook) {
        if (look == shown) return
        val earlier = kept?.takeIf { it.first.background == look.background && it.first.glaze == look.glaze }
        if (earlier != null) sheets = earlier.second else if (shown?.background != look.background) sheets = null
        shown = look
    }

    suspend fun show(look: BackgroundLook, moving: Boolean) {
        prepare(look)
        if (look.background.kind == BackgroundKind.ANIMATED) animate(look, moving) else settle(look)
    }

    private suspend fun settle(look: BackgroundLook) {
        if (kept?.first == look) return
        for (side in listOf(PREVIEW_SIDE, null)) {
            sheets = draw(look, look.frame(NewTabBackgrounds.STILL, side), glazes = side != null) ?: return
        }
        sheets?.let { kept = look to it }
    }

    private suspend fun animate(look: BackgroundLook, moving: Boolean) {
        if (moving) clock.rest()
        var draws = 0
        do {
            if (moving) clock.advance(now())
            val drawn = draw(look, look.frame(clock.seconds), glazes = draws % DRAWS_PER_GLAZE == 0) ?: return
            sheets = drawn
            kept = look to drawn
            draws += 1
            if (moving) delay(TICK_MILLIS)
        } while (moving)
    }

    private suspend fun draw(look: BackgroundLook, frame: BackgroundFrame, glazes: Boolean): BackgroundSheets? = withContext(drawing) {
        scenes.draw(look.background.id, frame, look.glaze.takeIf { glazes })?.let { scene ->
            BackgroundSheets(scene.picture.image(), scene.surfaces?.panel?.image(), scene.surfaces?.ground?.image(), scene.surfaces?.shade?.image())
        }
    }?.over(sheets)

    companion object {
        const val TICK_MILLIS = 40L
        const val DRAWS_PER_GLAZE = 4
        const val PREVIEW_SIDE = 96
        private val clock = BackgroundClock(NewTabBackgrounds.STILL)
        private var kept: Pair<BackgroundLook, BackgroundSheets>? = null

        fun forgetKept() {
            kept = null
        }
    }
}
