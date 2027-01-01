package app.natki.mobile.i18n

import androidx.compose.runtime.Immutable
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
    val comingSoon: String,
    val unpair: String,
    val unpairTitle: (String) -> String,
    val unpairNote: String,
    val problem: (LinkProblem) -> String,
)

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
    comingSoon = "Coming soon",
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
            LinkProblem.NOT_PAIRED, LinkProblem.REFUSED -> "Pairing didn't work. Try again."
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
    comingSoon = "Sắp ra mắt",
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
            LinkProblem.NOT_PAIRED, LinkProblem.REFUSED -> "Chưa ghép được. Hãy thử lại."
        }
    },
)
