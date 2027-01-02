package app.natki.mobile.i18n

import androidx.compose.runtime.Immutable

/** Music that is on the phone as files. */
@Immutable
data class PhoneStrings(
    val title: String,
    val folders: String,
    val recentlyAdded: String,
    val storage: String,
    val allowNote: String,
    val allow: String,
    val openSettings: String,
    val nothing: String,
    val notAllowed: String,
    val fileGone: String,
    val fileLocked: String,
)

internal val EnglishPhoneStrings = PhoneStrings(
    title = "On this phone",
    folders = "Folders",
    recentlyAdded = "Recently added",
    storage = "Phone storage",
    allowNote = "Let Natki read your music files",
    allow = "Allow",
    openSettings = "Open settings",
    nothing = "No music files on this phone",
    notAllowed = "Tap to allow",
    fileGone = "This file is no longer on the phone.",
    fileLocked = "Natki may not read your music files.",
)

internal val VietnamesePhoneStrings = PhoneStrings(
    title = "Nhạc trong máy",
    folders = "Thư mục",
    recentlyAdded = "Mới thêm gần đây",
    storage = "Bộ nhớ máy",
    allowNote = "Cho phép Natki đọc file nhạc của bạn",
    allow = "Cho phép",
    openSettings = "Mở cài đặt",
    nothing = "Máy này chưa có file nhạc nào",
    notAllowed = "Chạm để cho phép",
    fileGone = "File này không còn trong máy.",
    fileLocked = "Natki chưa được phép đọc file nhạc.",
)
