package app.natki.mobile.i18n

import androidx.compose.runtime.Immutable
import app.natki.mobile.ui.guide.Lesson
import app.natki.mobile.ui.guide.Task

/** The first run, and the page in settings where it can be done again. */
@Immutable
data class GuideStrings(
    val title: String,
    val hello: String,
    val helloNote: String,
    val start: String,
    val skip: String,
    val next: String,
    val finish: String,
    val music: String,
    val musicNote: String,
    val youTubeNote: String,
    val computer: String,
    val computerNote: String,
    val fetch: String,
    val links: String,
    val linksNote: String,
    val name: String,
    val nameNote: String,
    val look: String,
    val lookNote: String,
    val ask: (Task) -> String,
    val lesson: (Lesson) -> String,
    val lessonDone: String,
    val practise: String,
    val whereIs: String,
    val fromLinks: String,
    val withComputer: String,
    val offline: String,
    val wrongLyrics: String,
    val stopsInBackground: String,
    val again: String,
    val skipped: String,
    val samplePlaylist: String,
)

internal val EnglishGuideStrings = GuideStrings(
    title = "How to use Natki",
    hello = "Welcome to Natki",
    helloNote = "All of YouTube Music, no sign-in needed.",
    start = "Get started",
    skip = "Skip",
    next = "Continue",
    finish = "Start listening",
    music = "Bring your music",
    musicNote = "Or bring nothing and just search for a song.",
    youTubeNote = "Ready now, no sign-in needed",
    computer = "Natki on your computer",
    computerNote = "Likes, playlists and history",
    fetch = "Get library",
    links = "Spotify, Apple Music",
    linksNote = "From a public playlist link",
    name = "What should we call you?",
    nameNote = "Leave it empty if you'd rather not say.",
    look = "Pick your player",
    lookNote = "You can change it later in Settings.",
    ask = {
        when (it) {
            Task.OPEN_PLAYER -> "Tap the song at the bottom to open the player"
            Task.SHOW_LYRICS -> "Tap the cover to see the lyrics"
            Task.BACK_TO_COVER -> "Tap the small cover to go back"
            Task.NEXT_SONG -> "Swipe the cover left for the next song"
            Task.HURRY -> "Hold the next button to listen twice as fast"
            Task.SHOW_QUEUE -> "Swipe up to see what plays next"
            Task.CLOSE_PLAYER -> "Pull down until the player folds away"
            Task.HOLD_SONG -> "Press and hold a song to open its menu"
            Task.DOWNLOAD -> "Choose Download to hear it without internet"
            Task.ADD_TO_PLAYLIST -> "Choose Add to playlist"
            Task.PULL_SONG -> "Pull a song to the right to play it next"
            Task.MOVE_SONG -> "Tap Edit, then drag a song by its handle"
        }
    },
    lesson = {
        when (it) {
            Lesson.PLAYER -> "The player"
            Lesson.SONGS -> "Songs"
            Lesson.QUEUE -> "The queue"
        }
    },
    lessonDone = "That's all of it",
    practise = "Try it out",
    whereIs = "Where to find it",
    fromLinks = "Bring a Spotify or Apple Music playlist",
    withComputer = "Share the library with a computer",
    offline = "Listen without internet",
    wrongLyrics = "Get other lyrics",
    stopsInBackground = "Music stops when the screen is off",
    again = "See the welcome again",
    skipped = "It's in Settings, under How to use Natki",
    samplePlaylist = "Late evening",
)

internal val VietnameseGuideStrings = GuideStrings(
    title = "Cách dùng",
    hello = "Chào mừng đến với Natki",
    helloNote = "Nghe nhạc từ YouTube Music, không cần đăng nhập.",
    start = "Bắt đầu",
    skip = "Bỏ qua",
    next = "Tiếp tục",
    finish = "Bắt đầu nghe",
    music = "Mang nhạc về",
    musicNote = "Chưa cần cũng được, cứ tìm bài rồi nghe.",
    youTubeNote = "Sẵn sàng, không cần đăng nhập",
    computer = "Natki trên máy tính",
    computerNote = "Bài thích, playlist và lịch sử",
    fetch = "Lấy thư viện",
    links = "Spotify, Apple Music",
    linksNote = "Từ link playlist công khai",
    name = "Gọi bạn là gì?",
    nameNote = "Để trống cũng được.",
    look = "Chọn kiểu trình phát",
    lookNote = "Đổi lại lúc nào cũng được trong Cài đặt.",
    ask = {
        when (it) {
            Task.OPEN_PLAYER -> "Chạm vào bài ở phía dưới để mở trình phát"
            Task.SHOW_LYRICS -> "Chạm vào bìa để xem lời"
            Task.BACK_TO_COVER -> "Chạm vào bìa nhỏ để quay lại"
            Task.NEXT_SONG -> "Vuốt bìa sang trái để qua bài kế tiếp"
            Task.HURRY -> "Giữ nút bài kế tiếp để nghe nhanh gấp đôi"
            Task.SHOW_QUEUE -> "Vuốt lên để xem các bài sắp phát"
            Task.CLOSE_PLAYER -> "Kéo xuống đến khi trình phát thu lại"
            Task.HOLD_SONG -> "Nhấn giữ một bài để mở menu"
            Task.DOWNLOAD -> "Chọn Tải xuống để nghe khi không có mạng"
            Task.ADD_TO_PLAYLIST -> "Chọn Thêm vào playlist"
            Task.PULL_SONG -> "Kéo một bài sang phải để phát tiếp theo"
            Task.MOVE_SONG -> "Chạm Sửa, rồi kéo tay nắm để đổi chỗ một bài"
        }
    },
    lesson = {
        when (it) {
            Lesson.PLAYER -> "Trình phát"
            Lesson.SONGS -> "Bài hát"
            Lesson.QUEUE -> "Hàng đợi"
        }
    },
    lessonDone = "Xong phần này",
    practise = "Tập thử",
    whereIs = "Tìm ở đâu",
    fromLinks = "Lấy playlist từ Spotify, Apple Music",
    withComputer = "Dùng chung thư viện với máy tính",
    offline = "Nghe khi không có mạng",
    wrongLyrics = "Đổi sang lời khác",
    stopsInBackground = "Nhạc dừng khi tắt màn hình",
    again = "Xem lại từ đầu",
    skipped = "Xem lại ở Cài đặt, mục Cách dùng",
    samplePlaylist = "Tối muộn",
)
