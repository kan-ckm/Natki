package app.natki.mobile.i18n

import androidx.compose.runtime.Immutable
import app.natki.mobile.core.Crossfeed
import app.natki.mobile.core.EqPreset
import app.natki.mobile.core.OrbitPreset
import app.natki.mobile.core.RoomPreset

/** How the music sounds: the Audio Lab, and how fast and how high a song is played. */
@Immutable
data class SoundStrings(
    val equalizer: String,
    val off: String,
    val ownMix: String,
    val preset: (EqPreset) -> String,
    val crossfade: String,
    val seconds: (Int) -> String,
    val tuning: String,
    val speed: String,
    val pitch: String,
    val normal: String,
    val faster: String,
    val slower: String,
    val higher: String,
    val lower: String,
    val reset: String,
    val lab: String,
    val orbit: String,
    val bestWithHeadphones: String,
    val orbitPreset: (OrbitPreset) -> String,
    val turnEvery: (String) -> String,
    val turnSpeed: String,
    val orbitDepth: String,
    val room: String,
    val roomPreset: (RoomPreset) -> String,
    val amount: String,
    val roomSize: String,
    val damping: String,
    val more: String,
    val preDelay: String,
    val lowCut: String,
    val stereo: String,
    val crossfeed: String,
    val crossfeedNote: String,
    val crossfeedStrength: (Crossfeed) -> String,
    val width: String,
    val balance: String,
    val center: String,
    val left: (Int) -> String,
    val right: (Int) -> String,
    val monoBass: String,
    val mono: String,
    val swapSides: String,
    val loudness: String,
    val loudnessNote: String,
    val boost: String,
    val compression: String,
    val keepMix: String,
    val mixName: String,
    val renameMix: String,
    val mixChanged: String,
    val undo: String,
    val original: String,
    val hearsOriginal: String,
    val tryOne: String,
    val quick: String,
    val byHand: String,
    val allSongs: String,
    val thisSong: String,
    val saveAsNew: String,
    val labSwitch: String,
    val others: (String) -> String,
    val updateMix: (String) -> String,
)

internal val EnglishSoundStrings = SoundStrings(
    equalizer = "Equalizer",
    off = "Off",
    ownMix = "My own",
    preset = {
        when (it) {
            EqPreset.FLAT -> "Flat"
            EqPreset.BASS -> "Bass"
            EqPreset.VOCAL -> "Vocal"
            EqPreset.WARM -> "Warm"
            EqPreset.BRIGHT -> "Bright"
            EqPreset.V_SHAPE -> "V-Shape"
            EqPreset.LATE_NIGHT -> "Late night"
        }
    },
    crossfade = "Crossfade",
    seconds = { "$it s" },
    tuning = "Speed and pitch",
    speed = "Speed",
    pitch = "Pitch",
    normal = "Normal",
    faster = "Faster",
    slower = "Slower",
    higher = "Higher",
    lower = "Lower",
    reset = "Reset",
    lab = "Audio Lab",
    orbit = "8D",
    bestWithHeadphones = "Best with headphones",
    orbitPreset = {
        when (it) {
            OrbitPreset.CHILL -> "Calm"
            OrbitPreset.BALANCED -> "Balanced"
            OrbitPreset.EXTREME -> "Extreme"
        }
    },
    turnEvery = { "$it s a turn" },
    turnSpeed = "Rotation speed",
    orbitDepth = "Distance",
    room = "Reverb",
    roomPreset = {
        when (it) {
            RoomPreset.ROOM -> "Room"
            RoomPreset.STUDIO -> "Studio"
            RoomPreset.BATHROOM -> "Bathroom"
            RoomPreset.PLATE -> "Plate"
            RoomPreset.HALL -> "Hall"
            RoomPreset.CATHEDRAL -> "Cathedral"
            RoomPreset.STADIUM -> "Stadium"
            RoomPreset.DREAMY -> "Dreamy"
        }
    },
    amount = "Amount",
    roomSize = "Room size",
    damping = "Soft walls",
    more = "More",
    preDelay = "Delay",
    lowCut = "Low cut",
    stereo = "Headphones and stereo",
    crossfeed = "Headphone crossfeed",
    crossfeedNote = "Like listening to speakers",
    crossfeedStrength = {
        when (it) {
            Crossfeed.OFF -> "Off"
            Crossfeed.SOFT -> "Soft"
            Crossfeed.MEDIUM -> "Medium"
            Crossfeed.STRONG -> "Strong"
        }
    },
    width = "Stereo width",
    balance = "Balance",
    center = "Center",
    left = { "Left $it" },
    right = { "Right $it" },
    monoBass = "Mono bass",
    mono = "Mono",
    swapSides = "Swap left and right",
    loudness = "Even loudness",
    loudnessNote = "For low volume and noisy places",
    boost = "Boost",
    compression = "Compression",
    keepMix = "Save",
    mixName = "Name of the mix",
    renameMix = "Rename",
    mixChanged = "Changed",
    undo = "Undo",
    original = "Original sound",
    hearsOriginal = "You hear the original",
    tryOne = "Pick one below to try it",
    quick = "Quick picks",
    byHand = "Set it yourself",
    allSongs = "All songs",
    thisSong = "This song",
    saveAsNew = "Save as a new one",
    labSwitch = "Audio Lab on",
    others = { "Other songs: $it" },
    updateMix = { "Update “$it”" },
)

internal val VietnameseSoundStrings = SoundStrings(
    equalizer = "Bộ chỉnh âm",
    off = "Tắt",
    ownMix = "Tự chỉnh",
    preset = {
        when (it) {
            EqPreset.FLAT -> "Phẳng"
            EqPreset.BASS -> "Trầm"
            EqPreset.VOCAL -> "Giọng hát"
            EqPreset.WARM -> "Ấm"
            EqPreset.BRIGHT -> "Sáng"
            EqPreset.V_SHAPE -> "Chữ V"
            EqPreset.LATE_NIGHT -> "Đêm khuya"
        }
    },
    crossfade = "Chuyển bài mờ dần",
    seconds = { "$it giây" },
    tuning = "Tốc độ và cao độ",
    speed = "Tốc độ",
    pitch = "Cao độ",
    normal = "Gốc",
    faster = "Nhanh hơn",
    slower = "Chậm hơn",
    higher = "Cao hơn",
    lower = "Thấp hơn",
    reset = "Về như cũ",
    lab = "Audio Lab",
    orbit = "8D",
    bestWithHeadphones = "Hay nhất khi đeo tai nghe",
    orbitPreset = {
        when (it) {
            OrbitPreset.CHILL -> "Nhẹ nhàng"
            OrbitPreset.BALANCED -> "Cân bằng"
            OrbitPreset.EXTREME -> "Mạnh"
        }
    },
    turnEvery = { "$it giây một vòng" },
    turnSpeed = "Tốc độ xoay",
    orbitDepth = "Độ xa",
    room = "Tiếng vang",
    roomPreset = {
        when (it) {
            RoomPreset.ROOM -> "Phòng"
            RoomPreset.STUDIO -> "Phòng thu"
            RoomPreset.BATHROOM -> "Phòng tắm"
            RoomPreset.PLATE -> "Tấm kim loại"
            RoomPreset.HALL -> "Khán phòng"
            RoomPreset.CATHEDRAL -> "Nhà thờ"
            RoomPreset.STADIUM -> "Sân vận động"
            RoomPreset.DREAMY -> "Mơ màng"
        }
    },
    amount = "Lượng vang",
    roomSize = "Cỡ phòng",
    damping = "Tường hút âm",
    more = "Chỉnh thêm",
    preDelay = "Độ trễ",
    lowCut = "Cắt trầm",
    stereo = "Tai nghe và stereo",
    crossfeed = "Crossfeed tai nghe",
    crossfeedNote = "Giống như nghe bằng loa",
    crossfeedStrength = {
        when (it) {
            Crossfeed.OFF -> "Tắt"
            Crossfeed.SOFT -> "Nhẹ"
            Crossfeed.MEDIUM -> "Vừa"
            Crossfeed.STRONG -> "Mạnh"
        }
    },
    width = "Độ rộng stereo",
    balance = "Cân bằng trái phải",
    center = "Giữa",
    left = { "Trái $it" },
    right = { "Phải $it" },
    monoBass = "Gom âm trầm vào giữa",
    mono = "Mono",
    swapSides = "Đổi bên trái phải",
    loudness = "Đều tiếng",
    loudnessNote = "Khi nghe nhỏ hoặc chỗ ồn",
    boost = "Tăng âm",
    compression = "Mức nén",
    keepMix = "Lưu",
    mixName = "Tên mẫu",
    renameMix = "Đổi tên",
    mixChanged = "Đã chỉnh",
    undo = "Hoàn tác",
    original = "Tiếng gốc",
    hearsOriginal = "Đang nghe tiếng gốc",
    tryOne = "Chọn một kiểu bên dưới để nghe thử",
    quick = "Chọn nhanh",
    byHand = "Tự chỉnh",
    allSongs = "Mọi bài",
    thisSong = "Bài này",
    saveAsNew = "Lưu thành mẫu mới",
    labSwitch = "Bật Audio Lab",
    others = { "Bài khác: $it" },
    updateMix = { "Cập nhật “$it”" },
)
