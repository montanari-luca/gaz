package com.ardia.android.ui

import android.app.Application
import com.ardia.mobile.BackgroundFrame
import com.ardia.mobile.BackgroundGlaze
import com.ardia.mobile.BackgroundKind
import com.ardia.mobile.BackgroundPixels
import com.ardia.mobile.BackgroundScene
import com.ardia.mobile.BackgroundSurfaces
import com.ardia.mobile.NewTabBackground
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class BackgroundPainterTest {
    private val drawn = mutableListOf<Pair<Double, Boolean>>()
    private var now = 1_000L
    private val painter = BackgroundPainter(::scene, Dispatchers.Unconfined) { now.also { now += 40 } }

    private fun scene(id: String, frame: BackgroundFrame, glaze: BackgroundGlaze?): BackgroundScene {
        check(id.isNotEmpty())
        drawn += frame.seconds to (glaze != null)
        val dot = BackgroundPixels(1u, 1u, byteArrayOf(0, 0, 0, -1))
        return BackgroundScene(dot, glaze?.let { BackgroundSurfaces(dot, dot, dot) })
    }

    private fun look(id: String, kind: BackgroundKind) = BackgroundLook(
        NewTabBackground(id, id, kind, dark = true, theme = listOf("#102040"), stars = emptyList()),
        width = 400f,
        height = 800f,
        scale = 3f,
        glaze = BackgroundGlaze(true, "#101010", listOf("#202020"), 0f),
    )

    @Before
    fun startFresh() = BackgroundPainter.forgetKept()

    @Test
    fun aBackgroundMovesOnlyWhileSeenInFrontAndWithMotionAndPowerToSpare() {
        val moving = BackgroundMotion(isVisible = true, isActive = true, reducesMotion = false, savesPower = false)
        assertTrue(moving.runs)
        assertFalse(moving.copy(isVisible = false).runs)
        assertFalse(moving.copy(isActive = false).runs)
        assertFalse(moving.copy(reducesMotion = true).runs)
        assertFalse(moving.copy(savesPower = true).runs)
    }

    @Test
    fun timeAwayFromThePageNeverMakesThePictureJump() {
        val clock = BackgroundClock(10.0)
        clock.advance(100_000)
        assertEquals(10.0, clock.seconds, 1e-9)
        clock.advance(100_040)
        assertEquals(10.04, clock.seconds, 1e-9)
        clock.advance(500_000)
        assertEquals(10.14, clock.seconds, 1e-9)
        clock.rest()
        clock.advance(900_000)
        assertEquals(10.14, clock.seconds, 1e-9)
    }

    @Test
    fun aStaticBackgroundIsDrawnTwiceAndThenKept() = runBlocking {
        val look = look("still", BackgroundKind.STILL)
        painter.show(look, moving = true)
        assertEquals(listOf(NewTabBackgrounds.STILL to true, NewTabBackgrounds.STILL to false), drawn)
        assertNotNull(painter.sheets?.panel)
        painter.show(look, moving = true)
        assertEquals(2, drawn.size)
    }

    @Test
    fun aStoppedAnimatedBackgroundHoldsOneFrame() = runBlocking {
        painter.show(look("moving", BackgroundKind.ANIMATED), moving = false)
        assertEquals(1, drawn.size)
    }

    @Test
    fun anAnimatedBackgroundDrawsUntilItIsCancelled() = runBlocking {
        val showing = launch { painter.show(look("moving", BackgroundKind.ANIMATED), moving = true) }
        while (drawn.size < 5) delay(5)
        showing.cancelAndJoin()
        val stopped = drawn.size
        delay(BackgroundPainter.TICK_MILLIS * 3)
        assertEquals(stopped, drawn.size)
        assertEquals(listOf(true, false, false, false, true), drawn.take(5).map { it.second })
        assertTrue(drawn[4].first > drawn[0].first)
    }
}
