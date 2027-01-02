package app.natki.mobile

import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import app.natki.mobile.core.CollectionKind
import app.natki.mobile.core.HomeItem
import app.natki.mobile.core.HomeSection
import app.natki.mobile.core.ShelfReason
import app.natki.mobile.core.Track
import app.natki.mobile.i18n.AppLanguage
import app.natki.mobile.i18n.stringsFor
import app.natki.mobile.ui.BannerKind
import app.natki.mobile.ui.bannerCards
import app.natki.mobile.ui.components.IslandPath
import app.natki.mobile.ui.components.MenuSpot
import app.natki.mobile.ui.components.PlanetFilm
import app.natki.mobile.ui.components.UnfoldState
import app.natki.mobile.ui.pageAfterSwipe
import app.natki.mobile.ui.reelDistance
import app.natki.mobile.ui.swipeDirection
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class IslandAndBannerTest {
    private val words = stringsFor(AppLanguage.EN).screens
    private fun song(id: String, artist: String = "Artist $id") = Track(id = id, title = id, artist = artist, thumbnail = "https://covers/$id")
    private fun shelf(id: String, vararg items: HomeItem) = HomeSection(id, "Shelf $id", items.toList())

    @Test
    fun everyQuickSwipeOfTheBannerCounts() {
        assertEquals(1, pageAfterSwipe(0.3f, 1, heading = null, lastPage = 5))
        // Caught while still on its way from 1 to 2, before and after the middle
        assertEquals(3, pageAfterSwipe(1.3f, 1, heading = 2, lastPage = 5))
        assertEquals(3, pageAfterSwipe(1.9f, 1, heading = 2, lastPage = 5))
        assertEquals(1, pageAfterSwipe(1.6f, -1, heading = 2, lastPage = 5))
        assertEquals(1, pageAfterSwipe(2.4f, -1, heading = 2, lastPage = 5))
        // Only touched, it goes on to where it was going
        assertEquals(2, pageAfterSwipe(1.3f, 0, heading = 2, lastPage = 5))
        assertEquals(5, pageAfterSwipe(5f, 1, heading = null, lastPage = 5))
        assertEquals(0, pageAfterSwipe(0f, -1, heading = null, lastPage = 5))
        // Over too soon to have a speed, or only nudged
        assertEquals(1, swipeDirection(6f, 0.02f, moving = false))
        assertEquals(-1, swipeDirection(0f, -0.25f, moving = false))
        assertEquals(0, swipeDirection(0f, 0.08f, moving = false))
        assertEquals(1, swipeDirection(0f, 0.08f, moving = true))
    }

    @Test
    fun thePlanetsFilmRunsFromItsFirstPictureToItsLast() {
        assertEquals(listOf(0, 0, 32, 63, 63), listOf(-0.1f, 0f, 0.5f, 1f, 1.2f).map(PlanetFilm::frame))
    }

    @Test
    fun theIslandGrowsOutOfTheBarAndLandsSquareOnTheScreen() {
        val bar = Rect(12f, 600f, 348f, 730f)
        val screen = Size(360f, 800f)
        assertEquals(bar, IslandPath.frame(bar, screen, 0f))
        assertEquals(Rect(0f, 0f, 360f, 800f), IslandPath.frame(bar, screen, 1f))
        val past = IslandPath.frame(bar, screen, 1.05f)
        assertTrue("Past the end it still covers every edge", past.left < 0f && past.top < 0f && past.right > 360f && past.bottom > 800f)
        assertEquals(24f, IslandPath.corner(24f, 34f, 0f), 0.01f)
        assertEquals(0f, IslandPath.corner(24f, 34f, 1f), 0.01f)
        assertTrue("Rounds out on the way", IslandPath.corner(24f, 34f, 0.5f) > 24f)
        assertTrue("A spring that shoots over the end keeps a drawable corner", IslandPath.corner(24f, 34f, 1.05f) >= 0f)
    }

    @Test
    fun aSheetGrowsOutOfTheButtonIntoItsOwnPlace() {
        val button = Rect(300f, 200f, 348f, 248f)
        val sheet = Rect(8f, 400f, 352f, 790f)
        assertEquals(button, IslandPath.frame(button, sheet, 0f))
        assertEquals(sheet, IslandPath.frame(button, sheet, 1f))
        val past = IslandPath.frame(button, sheet, 1.05f)
        assertTrue("Past the end it swells on every side", past.left < 8f && past.top < 400f && past.right > 352f && past.bottom > 790f)
    }

    @Test
    fun aMenuStaysAtItsButtonAndOnTheScreen() {
        val room = Rect(0f, 0f, 360f, 800f)
        val menu = Size(220f, 300f)
        fun spot(button: Rect) = MenuSpot.of(button, menu, room, 2f)
        assertEquals("Under a button on the left", MenuSpot(10f, 242f, isAbove = false, isRight = false), spot(Rect(10f, 200f, 90f, 240f)))
        assertEquals("Along the right edge of a button on the right", MenuSpot(130f, 92f, isAbove = false, isRight = true), spot(Rect(310f, 50f, 350f, 90f)))
        assertEquals("Above a button near the lower edge", MenuSpot(10f, 398f, isAbove = true, isRight = false), spot(Rect(10f, 700f, 90f, 740f)))
        val low = MenuSpot.of(Rect(10f, 100f, 90f, 140f), menu, Rect(0f, 0f, 360f, 320f), 2f)
        assertEquals("On a low screen it covers its button before it leaves the screen", 20f, low.top, 0.01f)
    }

    @Test
    fun aSheetGoesWithAFlickOrAQuarterOfTheWay() {
        assertTrue(UnfoldState.letsGo(pull = 10f, height = 400f, velocity = 2000f, flick = 700f))
        assertFalse(UnfoldState.letsGo(pull = 300f, height = 400f, velocity = -2000f, flick = 700f))
        assertTrue(UnfoldState.letsGo(pull = 120f, height = 400f, velocity = 0f, flick = 700f))
        assertFalse(UnfoldState.letsGo(pull = 80f, height = 400f, velocity = 0f, flick = 700f))
    }

    @Test
    fun lettingGoDecidesByFlickFirstAndPlaceSecond() {
        assertTrue(IslandPath.opensOnRelease(wasOpen = false, progress = 0.05f, velocity = -2000f, flick = 700f))
        assertFalse(IslandPath.opensOnRelease(wasOpen = true, progress = 0.95f, velocity = 2000f, flick = 700f))
        assertTrue(IslandPath.opensOnRelease(wasOpen = true, progress = 0.9f, velocity = 0f, flick = 700f))
        assertFalse(IslandPath.opensOnRelease(wasOpen = true, progress = 0.7f, velocity = 0f, flick = 700f))
        assertFalse(IslandPath.opensOnRelease(wasOpen = false, progress = 0.1f, velocity = 0f, flick = 700f))
    }

    @Test
    fun theBannerGoesFromResumeToRandomToOnePickPerShelf() {
        val pool = listOf("a", "b", "c", "d").map(::song)
        val album = HomeItem.Collection("al", "Album", "Artist", "https://covers/al", CollectionKind.YT_PLAYLIST)
        val cards = bannerCards(
            words, hour = 9, resume = listOf(song("a")), pool = pool,
            shelves = listOf(shelf("1", HomeItem.Song(song("a")), HomeItem.Song(song("b"))), shelf("2", album), shelf("3", album)),
        )
        assertEquals(listOf(BannerKind.RESUME, BannerKind.RANDOM, BannerKind.PICK, BannerKind.PICK), cards.map { it.kind })
        assertEquals(words.goodMorning, cards[0].title)
        assertEquals("The song to resume is not offered again", "b", cards[2].song?.id)
        assertEquals("An album is shown once", album, cards[3].collection)
    }

    @Test
    fun theBannerNamesTheReasonAndShowsAnArtistOnlyOnce() {
        val shelves = listOf(
            HomeSection("1", "Lemon", listOf(HomeItem.Song(song("a", "Ann"))), ShelfReason.BECAUSE_YOU_LIKE),
            shelf("2", HomeItem.Song(song("b", "ann, Bo")), HomeItem.Song(song("c", "Cy"))),
        )
        val cards = bannerCards(words, 9, emptyList(), emptyList(), shelves)
        assertEquals(listOf("a", "c"), cards.map { it.song?.id })
        assertEquals("Because you like Lemon", words.shelfTitle(shelves[0]))
    }

    @Test
    fun aNewLibraryHasNoBannerAndABigHomeStopsAtSix() {
        assertTrue(bannerCards(words, 9, emptyList(), emptyList(), emptyList()).isEmpty())
        val shelves = (1..20).map { shelf("$it", HomeItem.Song(song("s$it"))) }
        assertEquals(6, bannerCards(words, 23, listOf(song("a")), shelves.map { song(it.id) }, shelves).size)
    }

    @Test
    fun theReelTakesTheShortWayRound() {
        assertEquals(0f, reelDistance(3, 11f, 8), 0.001f)
        assertEquals(-1f, reelDistance(7, 8f, 8), 0.001f)
        assertEquals(1.5f, reelDistance(1, 7.5f, 8), 0.001f)
    }
}
