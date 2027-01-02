package app.natki.mobile.ui.guide

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Where someone can be while practising. */
enum class Place {
    LIST, MENU, COVER, LYRICS, QUEUE;

    val isPlayer: Boolean get() = this == COVER || this == LYRICS || this == QUEUE
}

/** One thing to do, [at] a place. It is done by getting to its [goal], or when the practice is told if it has none. */
enum class Task(val at: Place, val goal: Place? = null) {
    OPEN_PLAYER(Place.LIST, Place.COVER),
    SHOW_LYRICS(Place.COVER, Place.LYRICS),
    BACK_TO_COVER(Place.LYRICS, Place.COVER),
    NEXT_SONG(Place.COVER),
    HURRY(Place.COVER),
    SHOW_QUEUE(Place.COVER, Place.QUEUE),
    CLOSE_PLAYER(Place.COVER, Place.LIST),
    HOLD_SONG(Place.LIST, Place.MENU),
    DOWNLOAD(Place.MENU),
    ADD_TO_PLAYLIST(Place.MENU),
    PULL_SONG(Place.LIST),
    MOVE_SONG(Place.QUEUE),
}

enum class Lesson(vararg val tasks: Task) {
    PLAYER(Task.OPEN_PLAYER, Task.SHOW_LYRICS, Task.BACK_TO_COVER, Task.NEXT_SONG, Task.HURRY, Task.SHOW_QUEUE, Task.CLOSE_PLAYER),
    SONGS(Task.HOLD_SONG, Task.DOWNLOAD, Task.ADD_TO_PLAYLIST, Task.PULL_SONG),
    QUEUE(Task.OPEN_PLAYER, Task.SHOW_QUEUE, Task.MOVE_SONG),
}

/** How far someone is in a [lesson]. Whoever wanders off is first asked back to where the next thing is done. */
@Stable
class Practice(val lesson: Lesson, done: Int = 0) {
    var place by mutableStateOf(Place.LIST)
        private set
    var done by mutableStateOf(done)
        private set

    val isDone: Boolean get() = done == lesson.tasks.size

    /** What to do now, null once there is nothing left. */
    val ask: Task? get() = lesson.tasks.getOrNull(done)?.let { wayTo(it) }

    fun wentTo(next: Place) {
        place = next
        if (lesson.tasks.getOrNull(done)?.goal == next) done++
    }

    fun did(task: Task) {
        if (lesson.tasks.getOrNull(done) == task) done++
    }

    private fun wayTo(task: Task): Task = when {
        // Folding the player away works from all of its pages
        place == task.at || task == Task.CLOSE_PLAYER && place.isPlayer -> task
        !task.at.isPlayer && place.isPlayer -> Task.CLOSE_PLAYER
        // A menu lies over the list, what is asked for there can be read through it
        task.at == Place.LIST -> task
        task.at == Place.MENU -> Task.HOLD_SONG
        !place.isPlayer -> Task.OPEN_PLAYER
        place != Place.COVER -> Task.BACK_TO_COVER
        task.at == Place.QUEUE -> Task.SHOW_QUEUE
        else -> Task.SHOW_LYRICS
    }
}

/** The pages of the first run. The last ones are practised, each on its own [lesson]. */
enum class GuideStep(val lesson: Lesson? = null) {
    HELLO,
    MUSIC,
    NAME,
    LOOK,
    PLAYER(Lesson.PLAYER),
    SONGS(Lesson.SONGS);

    val next: GuideStep? get() = entries.getOrNull(ordinal + 1)
    val before: GuideStep? get() = entries.getOrNull(ordinal - 1)
}

/** What lies over the app to show how it works. */
sealed interface Guide {
    /** All of it, from the first page on. */
    data class Tour(val step: GuideStep = GuideStep.HELLO) : Guide

    /** One lesson, done again. */
    data class Drill(val lesson: Lesson) : Guide
}

/** How far the first run has come, as it is kept between two runs of the app. */
object GuideProgress {
    const val DONE = "DONE"

    /** Null when nobody needs it: it is over, or someone who has music was here before there was a guide. */
    fun resume(kept: String, hasMusic: Boolean): GuideStep? = when {
        kept == DONE -> null
        kept.isEmpty() -> GuideStep.HELLO.takeIf { !hasMusic }
        else -> GuideStep.entries.firstOrNull { it.name == kept } ?: GuideStep.HELLO
    }
}
