// The desktop app's font and icons, turned into Android resources at build time so both apps always draw the same ones

import javax.xml.parsers.DocumentBuilderFactory
import org.w3c.dom.Element

val assets = rootDir.resolve("../../native/assets")
val fonts = listOf("inter_semibold", "inter_bold")
val icons = listOf(
    "album", "arrowLeft", "artist", "calendar", "chart", "check", "chevron", "clock", "close", "computer", "copy", "download", "downloadDone",
    "droplet", "edit", "evenVolume", "explicit", "flask", "folder", "globe", "graphicEq", "grid", "headphones", "heart", "heartFilled",
    "home", "homeFilled", "hourglass", "image", "import", "info", "jumpOver", "library", "libraryFilled", "link", "list", "lyrics", "minus", "minusCircle",
    "moon", "more", "motion", "music", "next", "palette", "pause", "phone", "pin", "play", "playlistAdd", "playlistPlay", "plus", "prev", "profile", "pulse",
    "queue", "queueMusic", "radio", "repeat", "repeatOff", "repeatOne", "robot", "search", "searchFilled", "select", "settings", "share", "shuffle",
    "signOut", "silence", "slides", "softLines", "sortAz", "swap", "textSize", "touch", "trash", "undo", "update", "volume", "wifi", "appleMusic", "spotify", "youtubeMusic",
    "block", "crossfade", "dislike", "equalizer", "follow", "following", "orbit", "reverb", "speaker", "speed", "translate", "versions",
)

fun numbers(text: String) = text.trim().split(Regex("[\\s,]+")).map { it.toFloat() }

fun outline(shape: Element): String? {
    fun at(name: String) = shape.getAttribute(name).ifEmpty { "0" }.toFloat()
    fun points() = numbers(shape.getAttribute("points")).chunked(2).joinToString(" L") { (x, y) -> "$x,$y" }
    return when (shape.tagName) {
        "path" -> shape.getAttribute("d")
        "line" -> "M${at("x1")},${at("y1")} L${at("x2")},${at("y2")}"
        "polyline" -> "M${points()}"
        "polygon" -> "M${points()} Z"
        "circle" -> at("r").let { r -> "M${at("cx") - r},${at("cy")} a$r,$r 0 1,0 ${2 * r},0 a$r,$r 0 1,0 ${-2 * r},0 Z" }
        "rect" -> {
            val (w, h) = at("width") to at("height")
            val r = at("rx")
            "M${at("x") + r},${at("y")} h${w - 2 * r} a$r,$r 0 0,1 $r,$r v${h - 2 * r} a$r,$r 0 0,1 ${-r},$r " +
                "h${2 * r - w} a$r,$r 0 0,1 ${-r},${-r} v${2 * r - h} a$r,$r 0 0,1 $r,${-r} Z"
        }
        else -> error("${shape.tagName} in an icon is not handled yet")
    }
}

fun androidIcon(svg: File): String {
    val root = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(svg).documentElement
    val (left, top, width, height) = numbers(root.getAttribute("viewBox"))
    val nodes = root.childNodes
    val paths = (0 until nodes.length).mapNotNull { nodes.item(it) as? Element }.joinToString("\n") { shape ->
        fun look(name: String, otherwise: String) = shape.getAttribute(name).ifEmpty { root.getAttribute(name) }.ifEmpty { otherwise }
        buildString {
            append("<path android:pathData=\"${outline(shape)}\"")
            if (look("fill", "black") != "none") append(" android:fillColor=\"#FFFFFFFF\"")
            if (look("fill-rule", "nonzero") == "evenodd") append(" android:fillType=\"evenOdd\"")
            if (look("stroke", "none") != "none") {
                append(" android:strokeColor=\"#FFFFFFFF\" android:strokeWidth=\"${look("stroke-width", "1")}\"")
                append(" android:strokeLineCap=\"${look("stroke-linecap", "butt")}\" android:strokeLineJoin=\"${look("stroke-linejoin", "miter")}\"")
            }
            append("/>")
        }
    }
    val scale = 24f / maxOf(width, height)
    return """<vector xmlns:android="http://schemas.android.com/apk/res/android" android:width="${width * scale}dp" android:height="${height * scale}dp"
 android:viewportWidth="$width" android:viewportHeight="$height"><group android:translateX="${-left}" android:translateY="${-top}">
$paths
</group></vector>"""
}

val desktopResDir = layout.buildDirectory.dir("generated/desktop-res")
val desktopRes by tasks.registering {
    description = "Turns the desktop app's font and icons into Android resources"
    inputs.files(fonts.map { assets.resolve("fonts/$it.ttf") }, icons.map { assets.resolve("icons/$it.svg") })
    inputs.file("desktop-assets.gradle.kts")
    outputs.dir(desktopResDir)
    doLast {
        val res = desktopResDir.get().asFile
        res.deleteRecursively()
        val fontDir = res.resolve("font").apply { mkdirs() }
        fonts.forEach { assets.resolve("fonts/$it.ttf").copyTo(fontDir.resolve("$it.ttf")) }
        val iconDir = res.resolve("drawable").apply { mkdirs() }
        icons.forEach { name ->
            val snake = name.replace(Regex("[A-Z]")) { "_" + it.value.lowercase() }
            iconDir.resolve("ic_$snake.xml").writeText(androidIcon(assets.resolve("icons/$name.svg")))
        }
    }
}
tasks.named("preBuild") { dependsOn(desktopRes) }
