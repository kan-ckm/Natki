package app.natki.mobile

import app.natki.mobile.playback.FocusPreset
import app.natki.mobile.playback.FocusTimerLogic
import app.natki.mobile.playback.FocusTimerUiState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FocusTimerLogicTest {
    @Test
    fun selectPresetResetsRemainingAndStopsTimer() {
        val running = FocusTimerUiState(
            preset = FocusPreset.FOCUS_25,
            isRunning = true,
            remainingMs = 45_000L,
        )
        val switched = FocusTimerLogic.selectPreset(running, FocusPreset.DEEP_50)
        assertEquals(FocusPreset.DEEP_50, switched.preset)
        assertEquals(50 * 60_000L, switched.remainingMs)
        assertFalse(switched.isRunning)
    }

    @Test
    fun startAndPausePreserveMonotonicRemainingTime() {
        val initial = FocusTimerUiState(preset = FocusPreset.BREAK_5)
        val (started, deadline) = FocusTimerLogic.start(initial, nowElapsedMs = 10_000L)
        assertTrue(started.isRunning)
        assertEquals(10_000L + 5 * 60_000L, deadline)

        val paused = FocusTimerLogic.pause(started, deadline, nowElapsedMs = 70_000L)
        assertFalse(paused.isRunning)
        assertEquals(4 * 60_000L, paused.remainingMs)

        assertEquals(0L, FocusTimerLogic.remainingFromDeadline(deadline, nowElapsedMs = deadline + 5_000L))
    }

    @Test
    fun completeAndResetUpdateStateProperly() {
        val initial = FocusTimerUiState(preset = FocusPreset.FOCUS_25, isRunning = true, remainingMs = 0L)
        val completed = FocusTimerLogic.complete(initial)
        assertFalse(completed.isRunning)
        assertEquals(1, completed.completedSessions)
        assertEquals(FocusPreset.FOCUS_25.durationMs, completed.remainingMs)

        val mid = completed.copy(isRunning = true, remainingMs = 123_000L)
        val reset = FocusTimerLogic.reset(mid)
        assertFalse(reset.isRunning)
        assertEquals(FocusPreset.FOCUS_25.durationMs, reset.remainingMs)
        assertEquals(1, reset.completedSessions)
    }
}
