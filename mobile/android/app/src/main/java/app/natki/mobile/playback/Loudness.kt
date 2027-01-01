package app.natki.mobile.playback

import kotlin.math.pow

/**
 * The share of full volume that brings a song to the loudness of the others, `evening` in native/src/audio/mod.rs.
 * A phone's player can't go over full volume, so a quiet song stays as it is.
 */
fun evenedVolume(loudnessDb: Double?): Float = loudnessDb?.let { 10.0.pow(-it / 20.0).toFloat().coerceIn(0.18f, 1f) } ?: 1f
