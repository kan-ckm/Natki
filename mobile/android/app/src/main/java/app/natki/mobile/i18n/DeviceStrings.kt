package app.natki.mobile.i18n

import androidx.compose.runtime.Immutable
import app.natki.mobile.core.link.Hold
import app.natki.mobile.core.link.LinkProblem

@Immutable
data class DeviceStrings(
    val title: String,
    val none: String,
    val pair: String,
    val pairAgain: String,
    val howTo: String,
    val scan: String,
    val typeCode: String,
    val showCode: String,
    val cameraOn: String,
    val cameraSettings: String,
    val typeAddress: String,
    val addressExample: String,
    val code: String,
    val connected: String,
    val looking: String,
    val notThere: String,
    val blocked: String,
    val forgotten: String,
    val sync: String,
    val syncNow: String,
    val autoSync: String,
    val shareAccounts: String,
    val allowThere: String,
    val syncWhat: String,
    val syncing: String,
    val syncedAt: (time: String) -> String,
    val brought: (likes: Int, playlists: Int) -> String,
    val allSame: String,
    val justCame: String,
    val isNew: String,
    val holdTitle: (onComputer: Boolean) -> String,
    val holdWhat: (Hold) -> String,
    val removeThem: String,
    val keepThem: String,
    val undo: String,
    val undoFirst: String,
    val undoTitle: String,
    val undoNote: String,
    val onlyHere: String,
    val everywhere: String,
    val unpair: String,
    val unpairTitle: (String) -> String,
    val unpairNote: String,
    val problem: (LinkProblem) -> String,
    val syncProblem: (LinkProblem) -> String,
)

private fun counted(count: Int, what: String) = if (count == 0) null else if (count == 1) "1 $what" else "$count ${what}s"

internal val EnglishDeviceStrings = DeviceStrings(
    title = "Devices",
    none = "Not paired",
    pair = "Pair with a computer",
    pairAgain = "Pair again",
    howTo = "Computer: Settings → Device integration → Add",
    scan = "Scan",
    typeCode = "Enter code",
    showCode = "Show code",
    cameraOn = "Turn on camera",
    cameraSettings = "Allow camera in settings",
    typeAddress = "Type an address",
    addressExample = "192.168.1.5",
    code = "6-digit code from the computer",
    connected = "Connected",
    looking = "Looking…",
    notThere = "Not on this Wi‑Fi",
    blocked = "Blocked by the computer's firewall",
    forgotten = "No longer paired",
    sync = "Library sync",
    syncNow = "Sync now",
    autoSync = "Sync by itself on Wi‑Fi",
    shareAccounts = "Share music accounts",
    allowThere = "Allow it on the computer under Devices",
    syncWhat = "Likes, playlists, history, lyrics",
    syncing = "Syncing…",
    syncedAt = { time -> "Synced $time" },
    brought = { likes, playlists -> "Added " + listOfNotNull(counted(likes, "liked song"), counted(playlists, "playlist")).joinToString(", ") },
    allSame = "Both libraries match",
    justCame = "Just came",
    isNew = "New",
    holdTitle = { onComputer -> if (onComputer) "Remove these from the computer too?" else "Remove these from this phone too?" },
    holdWhat = { hold -> listOfNotNull(counted(hold.playlists, "playlist"), counted(hold.likes, "liked song"), counted(hold.songs, "song")?.let { "$it in playlists" }).joinToString("\n") },
    removeThem = "Remove",
    keepThem = "Keep",
    undo = "Undo",
    undoFirst = "Undo the first sync",
    undoTitle = "Undo the first sync?",
    undoNote = "Both devices drop what they got from each other. Anything you changed since stays.",
    onlyHere = "This device",
    everywhere = "All devices",
    unpair = "Unpair",
    unpairTitle = { name -> "Unpair $name?" },
    unpairNote = "Your music stays on both devices.",
    problem = {
        when (it) {
            LinkProblem.AWAY -> "No answer. Check the Wi‑Fi and the computer's firewall."
            LinkProblem.BLOCKED -> "The computer's firewall blocks this phone"
            LinkProblem.NOT_AN_INVITE -> "That code isn't from Natki on a computer"
            LinkProblem.BAD_ADDRESS -> "That isn't an address like 192.168.1.5"
            LinkProblem.WRONG_CODE -> "That code didn't match"
            LinkProblem.NOT_PAIRING -> "The computer closed its pairing page. Open it again."
            LinkProblem.FULL -> "That computer has all the devices it takes"
            LinkProblem.TOO_OLD -> "Update Natki on the computer first"
            LinkProblem.NOT_PAIRED, LinkProblem.OFF, LinkProblem.REFUSED -> "Pairing didn't work. Try again."
        }
    },
    syncProblem = {
        when (it) {
            LinkProblem.AWAY -> "The computer isn't on this Wi‑Fi"
            LinkProblem.BLOCKED -> "Blocked by the computer's firewall"
            LinkProblem.OFF -> "Sharing is off on the computer"
            LinkProblem.TOO_OLD -> "Update Natki on the computer first"
            LinkProblem.NOT_PAIRED -> "No longer paired"
            else -> "Sync didn't work. Try again."
        }
    },
)

internal val VietnameseDeviceStrings = DeviceStrings(
    title = "Thiết bị",
    none = "Chưa ghép",
    pair = "Ghép với máy tính",
    pairAgain = "Ghép lại",
    howTo = "Máy tính: Cài đặt → Liên kết thiết bị → Thêm",
    scan = "Quét",
    typeCode = "Nhập mã",
    showCode = "Hiện mã",
    cameraOn = "Bật camera",
    cameraSettings = "Cho phép camera trong cài đặt",
    typeAddress = "Nhập địa chỉ",
    addressExample = "192.168.1.5",
    code = "Mã 6 số trên máy tính",
    connected = "Đã kết nối",
    looking = "Đang tìm…",
    notThere = "Không thấy trên Wi‑Fi này",
    blocked = "Tường lửa trên máy tính đang chặn",
    forgotten = "Không còn ghép",
    sync = "Đồng bộ thư viện",
    syncNow = "Đồng bộ ngay",
    autoSync = "Tự đồng bộ khi có Wi‑Fi",
    shareAccounts = "Chia sẻ tài khoản nhạc",
    allowThere = "Cho phép trên máy tính, mục Thiết bị",
    syncWhat = "Bài thích, playlist, lịch sử, lời",
    syncing = "Đang đồng bộ…",
    syncedAt = { time -> "Đã đồng bộ lúc $time" },
    brought = { likes, playlists -> "Đã thêm " + listOfNotNull("$likes bài thích".takeIf { likes > 0 }, "$playlists playlist".takeIf { playlists > 0 }).joinToString(", ") },
    allSame = "Hai thư viện đã khớp",
    justCame = "Vừa nhận",
    isNew = "Mới",
    holdTitle = { onComputer -> if (onComputer) "Xóa cả trên máy tính?" else "Xóa cả trên điện thoại này?" },
    holdWhat = { hold ->
        listOfNotNull(
            "${hold.playlists} playlist".takeIf { hold.playlists > 0 },
            "${hold.likes} bài đã thích".takeIf { hold.likes > 0 },
            "${hold.songs} bài trong playlist".takeIf { hold.songs > 0 },
        ).joinToString("\n")
    },
    removeThem = "Xóa",
    keepThem = "Giữ lại",
    undo = "Hoàn tác",
    undoFirst = "Hoàn tác lần đồng bộ đầu",
    undoTitle = "Hoàn tác lần đồng bộ đầu?",
    undoNote = "Hai máy bỏ những gì đã nhận của nhau. Thay đổi bạn làm sau đó vẫn còn.",
    onlyHere = "Chỉ máy này",
    everywhere = "Mọi thiết bị",
    unpair = "Hủy ghép",
    unpairTitle = { name -> "Hủy ghép $name?" },
    unpairNote = "Nhạc vẫn còn trên cả hai máy.",
    problem = {
        when (it) {
            LinkProblem.AWAY -> "Máy tính không trả lời. Xem lại Wi‑Fi và tường lửa trên máy tính."
            LinkProblem.BLOCKED -> "Tường lửa trên máy tính đang chặn điện thoại này"
            LinkProblem.NOT_AN_INVITE -> "Đây không phải mã của Natki trên máy tính"
            LinkProblem.BAD_ADDRESS -> "Địa chỉ cần có dạng 192.168.1.5"
            LinkProblem.WRONG_CODE -> "Mã chưa đúng"
            LinkProblem.NOT_PAIRING -> "Máy tính đã đóng trang ghép. Hãy mở lại."
            LinkProblem.FULL -> "Máy tính đã ghép đủ số thiết bị"
            LinkProblem.TOO_OLD -> "Cập nhật Natki trên máy tính trước"
            LinkProblem.NOT_PAIRED, LinkProblem.OFF, LinkProblem.REFUSED -> "Chưa ghép được. Hãy thử lại."
        }
    },
    syncProblem = {
        when (it) {
            LinkProblem.AWAY -> "Không thấy máy tính trên Wi‑Fi này"
            LinkProblem.BLOCKED -> "Tường lửa trên máy tính đang chặn"
            LinkProblem.OFF -> "Máy tính đang tắt chia sẻ"
            LinkProblem.TOO_OLD -> "Cập nhật Natki trên máy tính trước"
            LinkProblem.NOT_PAIRED -> "Không còn ghép"
            else -> "Chưa đồng bộ được. Hãy thử lại."
        }
    },
)
