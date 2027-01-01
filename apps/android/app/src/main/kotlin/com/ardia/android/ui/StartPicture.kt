package com.ardia.android.ui

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.currentStateAsState
import com.ardia.android.theme.BackgroundInk
import com.ardia.design.Corners
import com.ardia.design.LookRgb
import com.ardia.design.Radius
import com.ardia.design.SystemAccessibility
import com.ardia.mobile.BackgroundStar
import com.ardia.mobile.NewTabBackground
import kotlin.math.roundToInt

private val pictureLift = 8.dp

internal data class StartPicture(val background: NewTabBackground, val painter: BackgroundPainter, val solid: Boolean)

internal object PictureAccess {
    private const val HIGH_CONTRAST_TEXT = "high_text_contrast_enabled"
    private const val NO_BLUR = "disable_window_blurs"

    fun solid(context: Context): Boolean =
        SystemAccessibility.increasedContrast(context) ||
            runCatching { Settings.Secure.getInt(context.contentResolver, HIGH_CONTRAST_TEXT, 0) == 1 }.getOrDefault(false) ||
            runCatching { Settings.Global.getInt(context.contentResolver, NO_BLUR, 0) == 1 }.getOrDefault(false)
}

@Composable
internal fun rememberIsResumed(): Boolean {
    val state by LocalLifecycleOwner.current.lifecycle.currentStateAsState()
    return state.isAtLeast(Lifecycle.State.RESUMED)
}

@Composable
internal fun rememberSavesPower(): Boolean {
    val context = LocalContext.current
    val power = remember(context) { context.getSystemService(PowerManager::class.java) }
    var saves by remember(power) { mutableStateOf(power?.isPowerSaveMode == true) }
    DisposableEffect(context, power) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                saves = power?.isPowerSaveMode == true
            }
        }
        context.registerReceiver(receiver, IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED))
        saves = power?.isPowerSaveMode == true
        onDispose { context.unregisterReceiver(receiver) }
    }
    return saves
}

internal fun Color.rgbHex(): String = LookRgb(red.toDouble(), green.toDouble(), blue.toDouble()).hexString

private fun DrawScope.sheet(image: ImageBitmap?, from: Offset = Offset.Zero, whole: Size = size) {
    image ?: return
    drawImage(image, dstOffset = IntOffset(-from.x.roundToInt(), -from.y.roundToInt()), dstSize = IntSize(whole.width.roundToInt(), whole.height.roundToInt()))
}

internal fun DrawScope.stars(stars: List<BackgroundStar>, whole: Size = size, scale: Float = 1f) {
    for (star in stars) {
        val radius = star.size.dp.toPx() * scale / 2f
        drawCircle(BackgroundInk.star.copy(alpha = star.glow), radius, Offset(star.across * whole.width + radius, star.down * whole.height + radius))
    }
}

@Composable
internal fun StartPicturePage(look: BackgroundLook, painter: BackgroundPainter, moving: Boolean, strip: Dp, modifier: Modifier = Modifier) {
    remember(painter, look) { painter.prepare(look) }
    LaunchedEffect(painter, look, moving) { painter.show(look, moving) }
    val scheme = MaterialTheme.colorScheme
    val waiting = remember(look.background) { Brush.verticalGradient(look.background.theme.mapNotNull { LookRgb.parse(it)?.color }.let { if (it.size > 1) it else listOf(Color.Gray, Color.Gray) }) }
    Box(
        modifier
            .fillMaxSize()
            .clearAndSetSemantics { }
            .drawBehind {
                drawRect(scheme.surface)
                sheet(painter.sheets?.ground)
            },
    ) {
        Surface(
            modifier = Modifier.fillMaxSize().padding(bottom = strip),
            shape = Corners.of(Radius.none, Radius.none, Radius.panel, Radius.panel),
            color = scheme.surface,
            shadowElevation = liftOf(pictureLift),
            border = flatEdge() ?: BorderStroke(1.dp, scheme.outlineVariant.copy(alpha = FLAT_EDGE)),
        ) {
            Box(
                Modifier.fillMaxSize().drawBehind {
                    val whole = Size(size.width, size.height + strip.toPx())
                    val sheets = painter.sheets
                    if (sheets == null) drawRect(waiting) else sheet(sheets.picture, whole = whole)
                    stars(look.background.stars, whole)
                    sheet(sheets?.shade, whole = whole)
                },
            )
        }
    }
}

@Composable
internal fun Modifier.frost(picture: StartPicture, shape: Shape, lift: Dp = 4.dp, atBottom: Boolean = false): Modifier {
    val plain = MaterialTheme.colorScheme.surfaceContainerLow
    var place by remember { mutableStateOf(Offset.Zero) }
    var screen by remember { mutableStateOf(Size.Zero) }
    return this
        .then(if (lift > 0.dp) Modifier.lifted(lift, shape) else Modifier)
        .clip(shape)
        .onGloballyPositioned {
            place = it.positionInRoot()
            screen = it.findRootCoordinates().size.toSize()
        }
        .drawBehind {
            drawRect(plain)
            if (picture.solid) return@drawBehind
            val from = if (atBottom) Offset((screen.width - size.width) / 2f, screen.height - size.height) else place
            sheet(picture.painter.sheets?.panel, from, screen)
        }
}
