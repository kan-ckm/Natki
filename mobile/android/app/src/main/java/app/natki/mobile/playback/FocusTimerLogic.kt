package app.natki.mobile.playback

enum class FocusPreset(val minutes: Int) {
    FOCUS_25(25),
    DEEP_50(50),
    BREAK_5(5),
    ;

    val durationMs: Long get() = minutes * 60_000L
}

data class FocusTimerUiState(
    val preset: FocusPreset = FocusPreset.FOCUS_25,
    val isRunning: Boolean = false,
    val remainingMs: Long = preset.durationMs,
    val autoPauseOnEnd: Boolean = true,
    val completedSessions: Int = 0,
)

/**
 * Pure Pomodoro timer transitions using monotonic elapsedRealtime deadlines
 * so backgrounded sessions stay exact without burning UI ticks.
 */
object FocusTimerLogic {
    fun remainingFromDeadline(deadlineElapsedMs: Long, nowElapsedMs: Long): Long =
        (deadlineElapsedMs - nowElapsedMs).coerceAtLeast(0L)

    fun selectPreset(state: FocusTimerUiState, preset: FocusPreset): FocusTimerUiState =
        state.copy(
            preset = preset,
            isRunning = false,
            remainingMs = preset.durationMs,
        )

    fun start(state: FocusTimerUiState, nowElapsedMs: Long): Pair<FocusTimerUiState, Long> {
        val effectiveRemaining = if (state.remainingMs > 0L) state.remainingMs else state.preset.durationMs
        val deadline = nowElapsedMs + effectiveRemaining
        return state.copy(isRunning = true, remainingMs = effectiveRemaining) to deadline
    }

    fun pause(
        state: FocusTimerUiState,
        deadlineElapsedMs: Long?,
        nowElapsedMs: Long,
    ): FocusTimerUiState {
        val remaining = deadlineElapsedMs?.let { remainingFromDeadline(it, nowElapsedMs) } ?: state.remainingMs
        return state.copy(isRunning = false, remainingMs = remaining)
    }

    fun reset(state: FocusTimerUiState): FocusTimerUiState =
        state.copy(isRunning = false, remainingMs = state.preset.durationMs)

    fun complete(state: FocusTimerUiState): FocusTimerUiState =
        state.copy(
            isRunning = false,
            remainingMs = state.preset.durationMs,
            completedSessions = state.completedSessions + 1,
        )
}
