package app.natki.mobile

import app.natki.mobile.core.link.Hold
import app.natki.mobile.core.link.LinkProblem
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.i18n.EnglishStrings
import app.natki.mobile.i18n.stringsFor
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class NatkiStringsTest {
    @Test
    fun aPhoneStartsInItsOwnLanguageIfThereIsOne() {
        assertEquals(AppLanguage.EN, AppLanguage.fromCode("ko"))
        AppLanguage.entries.forEach { assertEquals(it, AppLanguage.fromCode(it.code)) }
        fun starts(tag: String) = AppLanguage.of(Locale.forLanguageTag(tag))
        assertEquals(AppLanguage.VI, starts("vi-VN"))
        assertEquals(AppLanguage.DE, starts("de-AT"))
        assertEquals(AppLanguage.ZH_HANT, starts("zh-TW"))
        assertEquals(AppLanguage.ZH_HANT, starts("zh-Hant-HK"))
        assertEquals("Simplified is another script", AppLanguage.EN, starts("zh-CN"))
        assertEquals(AppLanguage.EN, starts("zh-Hans-HK"))
        assertEquals(AppLanguage.EN, starts("ko-KR"))
    }

    @Test
    fun textsAreNonBlankTouchFriendlyAndCalmInEveryLanguage() {
        val bundles = AppLanguage.entries.map(::stringsFor)
        val forbiddenEmoticons = listOf(":>", "<3", ":3", "@@")
        bundles.forEach { s ->
            val samples = listOf(
                s.navHome, s.navSearch, s.navLibrary, s.navSettings,
                s.retry, s.play, s.pause, s.shuffle, s.repeat, s.repeatOne, s.repeatOff,
                s.lyrics, s.queue, s.sleepTimer, s.settingsTitle,
                s.languageLabel, s.coverAccentLabel, s.reduceMotionLabel,
                s.ipFamilyLabel, s.resetSessionAction,
                s.audioServiceStarting, s.crashBannerCollapsed,
                s.alreadyInPlaylist, s.saveQueueAsPlaylist, s.saveQueueTitle,
                s.lyricsProviderAuto, s.lyricsSourceLabel, s.importLyricsFile,
                s.importLyricsUrl, s.importAction, s.lyricsImportFailed,
                s.lyricsUrlInvalid, s.jumpToCurrentLine,
                s.focusMode, s.focusTitle, s.focusPreset25, s.focusPreset50,
                s.focusPreset5, s.focusStart, s.focusPause, s.focusReset,
                s.focusAutoPause, s.focusAutoPauseDesc, s.focusSessionCompleted,
                s.queueSavedPlaylist("Mix", 3), s.focusSessionsDone(2),
                s.downloads.tab, s.downloads.download, s.downloads.removeDownload, s.downloads.cancelDownload, s.downloads.retryDownload,
                s.downloads.keepPermanently, s.downloads.statusDownloaded, s.downloads.statusQueued, s.downloads.statusDownloading, s.downloads.statusFailed,
                s.downloads.downloadsQueued(1), s.downloads.downloadsQueued(3), s.downloads.downloadsNothingNew, s.downloads.downloadsRemoved(2), s.downloads.downloadsCancelled(1), s.downloads.downloadsPaused, s.downloads.cancelAll, s.downloads.removeTitle(2), s.downloads.removeNote("8 MB"), s.downloads.cancelTitle(2),
                s.downloads.downloadKept, s.downloads.emptyDownloadsTitle, s.downloads.downloadLiked, s.downloads.storageFree("8 GB"), s.downloads.downloadsSummary(2, "8.0 MB"),
                s.downloads.downloadsWaitingWifi, s.downloads.smartSection, s.downloads.manualSection,
                s.downloads.settingsDownloadsSection, s.downloads.downloadWifiOnlyLabel,
                s.downloads.smartDownloadsLabel, s.downloads.smartDownloadsDesc, s.downloads.smartSourceLabel, s.downloads.smartSourceBoth,
                s.downloads.smartSourceRecent, s.downloads.smartSourceLiked, s.downloads.smartLimitLabel, s.downloads.clearSmartTitle,
                s.downloads.smartCleared(2), s.downloads.smartSongsLabel, s.downloads.smartUpdateNow, s.downloads.smartUpdated(0), s.downloads.smartUpdated(3), s.downloads.smartHeldUp,
                s.importLink.action, s.importLink.title, s.importLink.hint, s.importLink.linkLabel, s.importLink.start,
                s.importLink.stop, s.importLink.hide, s.importLink.notALink, s.importLink.reading, s.importLink.progress(1, 2),
                s.importLink.waiting(3), s.importLink.failed, s.importLink.done(1, 2, "Mix"), s.importLink.oneSongDone,
                s.importLink.nothingFound, s.importLink.stopped(1), s.importLink.cutShort, s.importLink.doubtful(1),
                s.importLink.doubtful(2), s.importLink.missing(1), s.importLink.missing(2), s.importLink.openPlaylist, s.importLink.view,
                s.importLink.toCheck, s.importLink.chooseVersion, s.importLink.keepAsIs, s.importLink.inUse,
                *s.phone.run { arrayOf(title, folders, recentlyAdded, storage, allowNote, allow, openSettings, nothing, notAllowed, fileGone, fileLocked) },
                s.importLink.heldBack, s.importLink.allowBackground,
                s.importLink.added(1), s.importLink.added(2), s.importLink.accountStopped(1), s.importLink.accountStopped(2),
                s.accounts.signInTo("Spotify"), s.accounts.bring(1), s.accounts.bring(2), s.accounts.listOf(1, 2), s.accounts.unread(1), s.accounts.unread(2),
                s.accounts.importedAt("12:45"), s.accounts.signOutTitle("Spotify"), s.accounts.chosenSongs(3, 5), s.accounts.signedInToo("Spotify"), s.importLink.followed(1), s.importLink.followed(2),
                *s.people.run {
                    arrayOf(
                        goToArtist, goToAlbum, startRadio, radio, noRadio, songInfo, share, artist, artists, album, chooseArtist, noArtist, noAlbum, about, showAll, showMore,
                        showLess, released, genre, writtenBy, producedBy, label, length, facts, aboutSong, sound, format, playsFrom, thisPhone, searching, noBrowser,
                    )
                },
                s.devices.title, s.devices.none, s.devices.pair, s.devices.pairAgain, s.devices.howTo, s.devices.typeAddress, s.devices.addressExample,
                s.devices.code, s.devices.connected, s.devices.looking, s.devices.notThere, s.devices.blocked, s.devices.scan, s.devices.typeCode, s.devices.showCode, s.devices.cameraOn, s.devices.cameraSettings, s.devices.forgotten, s.devices.sync, s.devices.syncNow, s.devices.syncWhat, s.devices.syncing, s.devices.allSame,
                s.devices.undo, s.devices.undoFirst, s.devices.undoTitle, s.devices.undoNote, s.devices.onlyHere, s.devices.everywhere, s.devices.syncedAt("12:45"), s.devices.brought(1, 2), s.devices.brought(0, 1),
                s.devices.autoSync, s.devices.shareAccounts, s.devices.allowThere, s.devices.holdTitle(true), s.devices.holdTitle(false), s.devices.holdWhat(Hold(true, 2, 3, 4)), s.devices.removeThem, s.devices.keepThem,
                s.devices.unpair, s.devices.unpairTitle("Desk"), s.devices.unpairNote,
                s.moreSongsError,
                s.screens.edit, s.screens.done, s.screens.dragToReorder, s.screens.seekBar, s.screens.removeFromPlaylist,
                s.screens.newPlaylistWithSong, s.screens.sortBy, s.screens.deletePlaylistTitle,
                s.screens.deletePlaylistNote("Mix"), s.screens.keepIt, s.screens.deletedLately, s.screens.deletedNote, s.screens.bringBack, s.screens.totalTime(5), s.screens.totalTime(75), s.screens.removeSongsTitle(1), s.screens.removeSongsTitle(2), s.screens.clearAll, s.screens.clearQueueTitle(1), s.screens.clearQueueTitle(2),
                s.screens.sortOwn, s.screens.filterAll, s.screens.save, s.screens.removeFromLibrary, s.screens.savedToLibrary,
                s.screens.goneFromLibrary(1), s.screens.goneFromLibrary(2), s.screens.chosen(2), s.screens.pinChosen,
                s.screens.removeChosenTitle(1), s.screens.removeChosenTitle(2), s.screens.removeChosenNote,
                s.screens.findInLibrary, s.screens.notInLibrary, s.screens.findOnline, s.screens.layout,
                s.screens.addMusic, s.screens.ownMusicOnly, s.screens.aboutSection, s.screens.checkNow,
                s.screens.profile.title, s.screens.profile.stranger, s.screens.profile.joined("Dec 31, 2026"), s.screens.profile.editName, s.screens.profile.namePlaceholder,
                s.screens.profile.photo, s.screens.profile.choosePhoto, s.screens.profile.removePhoto, s.screens.profile.photoFailed,
                s.screens.profile.liked(2), s.screens.profile.offline(2), s.screens.profile.playlists(1), s.screens.profile.playlists(2),
                s.screens.profile.insights, s.screens.profile.insightsNote, s.screens.profile.week, s.screens.profile.month, s.screens.profile.allTime,
                s.screens.profile.minutes, s.screens.profile.plays, s.screens.profile.songs, s.screens.profile.streak, s.screens.profile.rhythm,
                s.screens.profile.topSongs, s.screens.profile.topArtists, s.screens.profile.playCount(1), s.screens.profile.playCount(2),
                s.screens.profile.nothingYet,
                s.screens.settings.find, s.screens.settings.nothingFound, s.screens.settings.listening, s.screens.settings.look,
                s.screens.settings.library, s.screens.settings.system,
                s.screens.settings.autoplay, s.screens.settings.autoplayNote, s.screens.settings.evenVolume, s.screens.settings.skipSilence,
                s.screens.settings.beat, s.screens.settings.movingCover, s.screens.settings.video, s.screens.settings.skipFailed, s.screens.settings.skipped("Mix"), s.screens.settings.highQuality, s.screens.settings.dataSaving,
                s.screens.settings.textSize, s.screens.settings.small, s.screens.settings.medium, s.screens.settings.large, s.screens.settings.huge,
                s.screens.settings.softLines, s.screens.settings.sampleBefore, s.screens.settings.sampleNow, s.screens.settings.sampleNext,
                s.screens.settings.glass, s.screens.settings.bannerTurns, s.screens.settings.hideExplicit, s.screens.settings.hideAi,
                s.screens.settings.ownMusic, s.screens.settings.withSuggestions,
                s.screens.lyricsOptions, s.screens.lyricsTiming,
                s.screens.openPlayer, s.screens.nowPlaying, s.screens.continueListening, s.screens.goodMorning, s.screens.goodAfternoon,
                s.screens.goodEvening, s.screens.lateNight, s.screens.quickMix, s.screens.randomPlays, s.screens.youGot,
                s.screens.roll, s.screens.rolling, s.screens.view,
            ) + LinkProblem.entries.map(s.devices.problem) + LinkProblem.entries.map(s.devices.syncProblem)
            (samples.toList() + plainTexts(s)).forEach { text ->
                assertTrue("Expected non-blank localized text", text.isNotBlank())
                assertFalse("Use touch vocabulary (tap) instead of click: $text", text.contains("click", ignoreCase = true))
                forbiddenEmoticons.forEach { emoticon ->
                    assertFalse("No emoticons allowed in UI copy: $text", text.contains(emoticon))
                }
            }
        }
    }

    /** Copied over and forgotten. What is the same word in both is listed. */
    @Test
    fun everyLanguageHasItsOwnWords() {
        val english = plainTexts(EnglishStrings)
        val most = mapOf(AppLanguage.VI to 24, AppLanguage.DE to 40, AppLanguage.ZH_HANT to 10)
        most.forEach { (language, count) ->
            val same = english.zip(plainTexts(stringsFor(language))).filter { (a, b) -> a == b }.map { it.first }
            assertTrue("$language leaves ${same.size} in English: $same", same.size <= count)
        }
    }

    /** Every text that needs nothing filled in, also in the groups within: what is new can't be forgotten here. */
    private fun plainTexts(words: Any): List<String> = words.javaClass.declaredFields.flatMap { field ->
        field.isAccessible = true
        when {
            field.type == String::class.java -> listOf(field.get(words) as String)
            field.type.name.startsWith("app.natki.mobile.i18n.") -> plainTexts(field.get(words)!!)
            else -> emptyList()
        }
    }
}
