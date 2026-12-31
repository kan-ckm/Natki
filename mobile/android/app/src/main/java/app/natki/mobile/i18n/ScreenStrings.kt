package app.natki.mobile.i18n

/** Words shared by the lists and the player. */
data class ScreenStrings(
    val edit: String,
    val done: String,
    val dragToReorder: String,
    /** Short enough to sit next to three others, unlike the title of the liked songs. */
    val likedTab: String,
    val seekBar: String,
)

internal val EnglishScreenStrings = ScreenStrings(
    edit = "Edit",
    done = "Done",
    dragToReorder = "Drag to reorder",
    likedTab = "Liked",
    seekBar = "Position in the song",
)

internal val VietnameseScreenStrings = ScreenStrings(
    edit = "Sửa",
    done = "Xong",
    dragToReorder = "Kéo để sắp xếp",
    likedTab = "Đã thích",
    seekBar = "Vị trí trong bài",
)
