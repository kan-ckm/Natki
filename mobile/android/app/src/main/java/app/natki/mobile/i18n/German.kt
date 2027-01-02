package app.natki.mobile.i18n

import app.natki.mobile.core.Crossfeed
import app.natki.mobile.core.EqPreset
import app.natki.mobile.core.OrbitPreset
import app.natki.mobile.core.RoomPreset
import app.natki.mobile.core.ShelfReason
import app.natki.mobile.core.link.LinkProblem
import app.natki.mobile.ui.guide.Lesson
import app.natki.mobile.ui.guide.Task
import java.util.Locale

// The same words as native/src/i18n/de.rs wherever both apps have them

private fun songs(count: Int) = if (count == 1) "1 Song" else "$count Songs"

private val GermanDeviceStrings = DeviceStrings(
    title = "Geräte",
    none = "Nicht gekoppelt",
    pair = "Mit Computer koppeln",
    pairAgain = "Neu koppeln",
    howTo = "Computer: Einstellungen → Geräte → Hinzufügen",
    scan = "Scannen",
    typeCode = "Code eingeben",
    showCode = "Code anzeigen",
    cameraOn = "Kamera einschalten",
    cameraSettings = "Kamera in den Einstellungen erlauben",
    typeAddress = "Adresse eingeben",
    addressExample = "192.168.1.5",
    code = "6-stelliger Code vom Computer",
    connected = "Verbunden",
    looking = "Suche…",
    notThere = "Nicht in diesem WLAN",
    blocked = "Von der Firewall des Computers blockiert",
    forgotten = "Nicht mehr gekoppelt",
    sync = "Bibliothek abgleichen",
    syncNow = "Jetzt abgleichen",
    autoSync = "Im WLAN von selbst abgleichen",
    shareAccounts = "Musikkonten teilen",
    allowThere = "Am Computer unter Geräte erlauben",
    syncWhat = "Lieblingssongs, Playlists, Verlauf, Songtexte",
    syncing = "Gleiche ab…",
    syncedAt = { time -> "Abgeglichen: $time" },
    brought = { likes, playlists -> listOfNotNull(likedSongs(likes), playlists(playlists)).joinToString(", ") + " hinzugefügt" },
    allSame = "Beide Bibliotheken sind gleich",
    justCame = "Gerade dazugekommen",
    isNew = "Neu",
    holdTitle = { onComputer -> if (onComputer) "Auch vom Computer entfernen?" else "Auch von diesem Handy entfernen?" },
    holdWhat = { hold -> listOfNotNull(playlists(hold.playlists), likedSongs(hold.likes), hold.songs.takeIf { it > 0 }?.let { "${songs(it)} in Playlists" }).joinToString("\n") },
    removeThem = "Entfernen",
    keepThem = "Behalten",
    undo = "Rückgängig",
    undoFirst = "Ersten Abgleich rückgängig machen",
    undoTitle = "Ersten Abgleich rückgängig machen?",
    undoNote = "Beide Geräte geben her, was sie voneinander bekommen haben. Was du seitdem geändert hast, bleibt.",
    onlyHere = "Dieses Gerät",
    everywhere = "Alle Geräte",
    unpair = "Entkoppeln",
    unpairTitle = { name -> "$name entkoppeln?" },
    unpairNote = "Deine Musik bleibt auf beiden Geräten.",
    problem = {
        when (it) {
            LinkProblem.AWAY -> "Keine Antwort. Prüfe das WLAN und die Firewall des Computers."
            LinkProblem.BLOCKED -> "Die Firewall des Computers blockiert dieses Handy"
            LinkProblem.NOT_AN_INVITE -> "Dieser Code stammt nicht von Natki auf einem Computer"
            LinkProblem.BAD_ADDRESS -> "Das ist keine Adresse wie 192.168.1.5"
            LinkProblem.WRONG_CODE -> "Der Code stimmt nicht"
            LinkProblem.NOT_PAIRING -> "Der Computer hat die Kopplungsseite geschlossen. Öffne sie noch einmal."
            LinkProblem.FULL -> "Dieser Computer nimmt keine weiteren Geräte an"
            LinkProblem.TOO_OLD -> "Aktualisiere zuerst Natki auf dem Computer"
            LinkProblem.NOT_PAIRED, LinkProblem.OFF, LinkProblem.REFUSED -> "Koppeln hat nicht geklappt. Versuch es noch einmal."
        }
    },
    syncProblem = {
        when (it) {
            LinkProblem.AWAY -> "Der Computer ist nicht in diesem WLAN"
            LinkProblem.BLOCKED -> "Von der Firewall des Computers blockiert"
            LinkProblem.OFF -> "Das Teilen ist auf dem Computer ausgeschaltet"
            LinkProblem.TOO_OLD -> "Aktualisiere zuerst Natki auf dem Computer"
            LinkProblem.NOT_PAIRED -> "Nicht mehr gekoppelt"
            else -> "Der Abgleich hat nicht geklappt. Versuch es noch einmal."
        }
    },
)

private fun likedSongs(count: Int) = if (count == 0) null else if (count == 1) "1 Lieblingssong" else "$count Lieblingssongs"

private fun playlists(count: Int) = if (count == 0) null else if (count == 1) "1 Playlist" else "$count Playlists"

private val GermanDownloadStrings = DownloadStrings(
    tab = "Downloads",
    download = "Herunterladen",
    removeDownload = "Download entfernen",
    cancelDownload = "Download abbrechen",
    retryDownload = "Erneut herunterladen",
    keepPermanently = "Dauerhaft behalten",
    statusDownloaded = "Heruntergeladen",
    statusQueued = "Wartet auf Download",
    statusDownloading = "Wird heruntergeladen",
    statusFailed = "Download fehlgeschlagen",
    downloadsQueued = { count -> if (count == 1) "Zu den Downloads hinzugefügt" else "$count Songs zu den Downloads hinzugefügt" },
    downloadsNothingNew = "Schon heruntergeladen",
    downloadsRemoved = { n -> if (n == 1) "Download entfernt" else "$n Downloads entfernt" },
    downloadsCancelled = { n -> if (n == 1) "Download abgebrochen" else "$n Downloads abgebrochen" },
    downloadsPaused = "Pausiert",
    resume = "Fortsetzen",
    retryAll = "Erneut versuchen",
    cancelAll = "Alle abbrechen",
    selectAll = "Alle auswählen",
    selectNone = "Auswahl aufheben",
    removeCount = { n -> "$n entfernen" },
    removeTitle = { n -> if (n == 1) "Diesen Download entfernen?" else "$n Downloads entfernen?" },
    removeNote = { size -> "Gibt $size frei. Die Songs bleiben in deiner Bibliothek." },
    cancelTitle = { n -> if (n == 1) "Diesen Download abbrechen?" else "$n Downloads abbrechen?" },
    keepDownloading = "Weiter herunterladen",
    downloadKept = "Bleibt dauerhaft",
    emptyDownloadsTitle = "Noch nichts heruntergeladen",
    downloadLiked = "Lieblingssongs herunterladen",
    storageFree = { size -> "$size frei" },
    downloadsSummary = { count, size -> "${songs(count)} · $size" },
    downloadsWaitingWifi = "Downloads gehen im WLAN weiter",
    smartSection = "Smart Downloads",
    manualSection = "Deine Downloads",
    settingsDownloadsSection = "Downloads",
    downloadWifiOnlyLabel = "Nur im WLAN herunterladen",
    smartDownloadsLabel = "Smart Downloads",
    smartDownloadsDesc = "Behält im WLAN, was du oft hörst",
    smartSourceLabel = "Songs auswählen aus",
    smartSourceBoth = "Beides",
    smartSourceRecent = "Verlauf",
    smartSourceLiked = "Lieblinge",
    smartLimitLabel = "Speicherlimit",
    clearSmartTitle = "Speicher für Smart Downloads",
    smartCleared = { count -> "${songs(count)} entfernt" },
    smartSongsLabel = "Songlimit",
    smartUpdateNow = "Jetzt aktualisieren",
    smartUpdated = { count -> if (count == 0) "Keine neuen Songs" else "${songs(count)} neu gespeichert" },
    smartHeldUp = "Gerade nicht möglich, Natki versucht es später wieder",
)

private val GermanGuideStrings = GuideStrings(
    title = "So nutzt du Natki",
    hello = "Willkommen bei Natki",
    helloNote = "Ganz YouTube Music, ohne Anmeldung.",
    start = "Los geht's",
    skip = "Überspringen",
    next = "Weiter",
    finish = "Musik hören",
    music = "Bring deine Musik mit",
    musicNote = "Oder nichts mitbringen und einfach einen Song suchen.",
    youTubeNote = "Sofort bereit, ohne Anmeldung",
    computer = "Natki auf deinem Computer",
    computerNote = "Lieblingssongs, Playlists und Verlauf",
    fetch = "Bibliothek holen",
    links = "Spotify, Apple Music",
    linksNote = "Anmelden oder per Link",
    name = "Wie sollen wir dich nennen?",
    nameNote = "Lass es leer, wenn du es nicht sagen möchtest.",
    look = "Wähle deinen Player",
    lookNote = "Du kannst ihn später in den Einstellungen ändern.",
    ask = {
        when (it) {
            Task.OPEN_PLAYER -> "Tippe unten auf den Song, um den Player zu öffnen"
            Task.SHOW_LYRICS -> "Tippe auf das Cover, um den Songtext zu sehen"
            Task.BACK_TO_COVER -> "Tippe auf das kleine Cover, um zurückzugehen"
            Task.NEXT_SONG -> "Wische das Cover nach links für den nächsten Song"
            Task.HURRY -> "Halte die Weiter-Taste, um doppelt so schnell zu hören"
            Task.SHOW_QUEUE -> "Wische nach oben, um zu sehen, was als Nächstes kommt"
            Task.CLOSE_PLAYER -> "Ziehe nach unten, bis sich der Player einklappt"
            Task.HOLD_SONG -> "Halte einen Song gedrückt, um sein Menü zu öffnen"
            Task.DOWNLOAD -> "Wähle Herunterladen, um ihn ohne Internet zu hören"
            Task.ADD_TO_PLAYLIST -> "Wähle Zur Playlist"
            Task.PULL_SONG -> "Ziehe einen Song nach rechts, um ihn als Nächstes zu spielen"
            Task.MOVE_SONG -> "Tippe auf Bearbeiten und ziehe einen Song am Griff"
        }
    },
    lesson = {
        when (it) {
            Lesson.PLAYER -> "Der Player"
            Lesson.SONGS -> "Songs"
            Lesson.QUEUE -> "Die Warteschlange"
        }
    },
    lessonDone = "Das war alles",
    practise = "Ausprobieren",
    whereIs = "Wo du was findest",
    fromLinks = "Playlist von Spotify oder Apple Music mitbringen",
    withComputer = "Bibliothek mit einem Computer teilen",
    offline = "Ohne Internet hören",
    wrongLyrics = "Anderen Songtext holen",
    stopsInBackground = "Die Musik stoppt, wenn der Bildschirm aus ist",
    again = "Begrüßung noch einmal ansehen",
    skipped = "Du findest es in den Einstellungen unter So nutzt du Natki",
    samplePlaylist = "Später Abend",
)

private val GermanImportStrings = ImportStrings(
    action = "Per Link importieren",
    title = "Per Link importieren",
    hint = "Füge den Link zu einer öffentlichen Playlist, einem Album oder Song von Spotify oder Apple Music ein.",
    linkLabel = "Link",
    start = "Importieren",
    stop = "Stoppen",
    hide = "Ausblenden",
    notALink = "Das ist kein Link von Spotify oder Apple Music.",
    reading = "Liste wird gelesen…",
    progress = { done, total -> "Suche Songs $done / $total" },
    waiting = { secs -> "YouTube ist ausgelastet, neuer Versuch in $secs s" },
    failed = "Der Link ließ sich nicht öffnen. Prüfe, ob die Liste öffentlich ist und du online bist.",
    done = { found, total, title -> "$found von $total Songs in „$title“ importiert." },
    oneSongDone = "Zu den Lieblingssongs hinzugefügt.",
    nothingFound = "Keiner dieser Songs wurde auf YouTube gefunden.",
    stopped = { found -> "Nach $found Songs gestoppt. Importiere denselben Link noch einmal, um weiterzumachen." },
    cutShort = "Spotify teilt nur die ersten 100 Songs einer öffentlichen Liste.",
    doubtful = { n -> if (n == 1) "1 Song ist vielleicht eine andere Version" else "$n Songs sind vielleicht andere Versionen" },
    missing = { n -> "${songs(n)} nicht gefunden" },
    openPlaylist = "Öffnen",
    view = "Ansehen",
    added = { n -> "${songs(n)} hinzugefügt." },
    followed = { n -> if (n == 1) "Du folgst 1 weiteren Künstler." else "Du folgst $n weiteren Künstlern." },
    nothingNew = "Alles ist schon da.",
    accountStopped = { n -> "Gestoppt, bisher ${songs(n)} hinzugefügt." },
    accountFailed = "Die Listen wurden nicht geladen. Prüfe, ob du online bist.",
    heldBack = "Dein Handy hat den Import angehalten, während Natki ausgeblendet war.",
    allowBackground = "Im Hintergrund erlauben",
    toCheck = "Songs zu prüfen",
    chooseVersion = "Version wählen",
    keepAsIs = "Alle so lassen",
    inUse = "In Verwendung",
)

private val GermanAccountStrings = AccountStrings(
    title = "Musik importieren",
    signedOut = "Nicht angemeldet",
    expired = "Neu anmelden",
    signIn = "Anmelden",
    signInTo = { service -> "Bei $service anmelden" },
    checking = "Anmeldung läuft…",
    signInFailed = "Die Anmeldung hat nicht geklappt",
    pageFailed = "Die Seite ließ sich nicht öffnen",
    lists = "Deine Listen",
    librarySongs = "Songs in der Mediathek",
    artists = "Künstler, denen du folgst",
    chooseSongs = "Songs auswählen",
    chosenSongs = { chosen, all -> "$chosen von $all Songs" },
    playWith = "Mit diesem Konto abspielen",
    playWithNote = "YouTube könnte das Konto einschränken",
    signedInToo = { services -> "Bei $services angemeldet, wie am Computer" },
    isHere = "Schon da",
    chooseSome = "Listen auswählen",
    bring = { n -> if (n == 1) "1 Liste importieren" else "$n Listen importieren" },
    listOf = { at, all -> "Liste $at von $all" },
    unread = { n -> if (n == 1) "1 Liste wurde nicht geladen" else "$n Listen wurden nicht geladen" },
    neverImported = "Noch nichts importiert",
    importedAt = { time -> "Importiert $time" },
    autoImport = "Neue Songs beim Öffnen holen",
    readAgain = "Listen neu laden",
    undo = "Import zurücknehmen",
    undoNote = "Die Songs und Playlists daraus verlassen deine Bibliothek.",
    undone = "Import zurückgenommen",
    signOut = "Abmelden",
    signOutTitle = { service -> "Von $service abmelden?" },
    signOutNote = "Die importierte Musik bleibt.",
)

private val GermanPeopleStrings = PeopleStrings(
    locale = Locale.GERMAN,
    goToArtist = "Zum Künstler",
    goToAlbum = "Zum Album",
    startRadio = "Radio starten",
    radio = "Radio",
    noRadio = "Das Radio ließ sich nicht starten. Versuch es noch einmal.",
    songInfo = "Songdetails",
    share = "Teilen",
    artist = "Künstler",
    artists = "Künstler",
    album = "Album",
    chooseArtist = "Künstler auswählen",
    noArtist = "Dieser Künstler ließ sich nicht öffnen.",
    noAlbum = "Dieser Song ist auf keinem Album.",
    about = "Info",
    showAll = "Alle ansehen",
    showMore = "Mehr",
    showLess = "Weniger",
    released = "Erschienen",
    genre = "Genre",
    writtenBy = "Geschrieben von",
    producedBy = "Produziert von",
    label = "Label",
    length = "Länge",
    facts = "Details",
    aboutSong = "Über den Song",
    sound = "Klang",
    format = "Format",
    playsFrom = "Quelle",
    thisPhone = "Dieses Handy",
    searching = "Suche nach mehr…",
    noBrowser = "Keine App kann diesen Link öffnen.",
)

private val GermanPhoneStrings = PhoneStrings(
    title = "Lokale Musik",
    folders = "Ordner",
    recentlyAdded = "Zuletzt hinzugefügt",
    storage = "Telefonspeicher",
    allowNote = "Erlaube Natki, deine Musikdateien zu lesen",
    allow = "Erlauben",
    openSettings = "Einstellungen öffnen",
    nothing = "Keine Musikdateien auf diesem Handy",
    notAllowed = "Zum Erlauben tippen",
    fileGone = "Diese Datei ist nicht mehr auf dem Handy.",
    fileLocked = "Natki darf deine Musikdateien nicht lesen.",
)

private val GermanOwnStrings = OwnStrings(
    follow = "Folgen",
    following = "Gefolgt",
    followed = { name -> "Du folgst jetzt $name" },
    unfollowed = { name -> "Du folgst $name nicht mehr" },
    inYourLibrary = "In deiner Bibliothek",
    select = "Auswählen",
    selectSongs = "Songs auswählen",
    liked = { count -> "${songs(count)} zu den Lieblingssongs hinzugefügt" },
    added = { count -> "${songs(count)} zur Playlist hinzugefügt" },
    versions = "Andere Versionen",
    original = "Original",
    noVersions = "Keine andere Version gefunden.",
    versionChosen = "Ab jetzt wird diese Version gespielt",
    editSong = "Name und Cover ändern",
    songName = "Songtitel",
    artistName = "Künstler",
    chooseCover = "Cover auswählen",
    coverFailed = "Dieses Bild ließ sich nicht lesen.",
    resetNames = "Zurücksetzen",
    suggestLess = "Nicht vorschlagen",
    thisSong = "Diesen Song",
    hidden = "Nicht vorgeschlagen",
    hiddenCount = { count -> if (count == 0) "Nichts" else "$count" },
    nothingHidden = "Nichts ausgeblendet",
    suggestAgain = "Wieder vorschlagen",
    hiddenNow = { name -> "$name wird nicht mehr vorgeschlagen" },
    sharePicture = "Bild teilen",
    shareLink = "Link teilen",
    shareFailed = "Das Bild ließ sich nicht erstellen.",
    speaker = "Abspielen auf",
    noSpeakers = "Dieses Handy hat keine Liste der Lautsprecher.",
)

private val GermanProfileStrings = ProfileStrings(
    title = "Profil",
    stranger = "Unbekannt",
    joined = { "dabei seit $it" },
    editName = "Namen ändern",
    namePlaceholder = "Name",
    photo = "Foto",
    choosePhoto = "Foto auswählen",
    removePhoto = "Foto entfernen",
    photoFailed = "Dieses Foto ließ sich nicht öffnen",
    liked = { "$it Lieblinge" },
    offline = { "$it offline" },
    playlists = { if (it == 1) "1 Playlist" else "$it Playlists" },
    insights = "Hörstatistik",
    insightsNote = "Deine Hörgewohnheiten, auf diesem Gerät",
    week = "7 Tage",
    month = "30 Tage",
    allTime = "Insgesamt",
    minutes = "Minuten",
    plays = "Wiedergaben",
    songs = "Songs",
    streak = "Tage in Folge",
    rhythm = "Hörrhythmus",
    topSongs = "Top-Songs",
    topArtists = "Top-Künstler",
    playCount = { if (it == 1) "1 Wiedergabe" else "$it Wiedergaben" },
    nothingYet = "In diesem Zeitraum wurde noch nichts gespielt.",
)

private val GermanSoundStrings = SoundStrings(
    equalizer = "Equalizer",
    off = "Aus",
    ownMix = "Eigene",
    preset = {
        when (it) {
            EqPreset.FLAT -> "Neutral"
            EqPreset.BASS -> "Bass"
            EqPreset.VOCAL -> "Gesang"
            EqPreset.WARM -> "Warm"
            EqPreset.BRIGHT -> "Hell"
            EqPreset.V_SHAPE -> "V-Form"
            EqPreset.LATE_NIGHT -> "Spätabends"
        }
    },
    crossfade = "Crossfade",
    seconds = { "$it s" },
    tuning = "Tempo und Tonhöhe",
    speed = "Tempo",
    pitch = "Tonhöhe",
    normal = "Normal",
    faster = "Schneller",
    slower = "Langsamer",
    higher = "Höher",
    lower = "Tiefer",
    reset = "Zurücksetzen",
    lab = "Audio Lab",
    orbit = "8D",
    bestWithHeadphones = "Am besten mit Kopfhörern",
    orbitPreset = {
        when (it) {
            OrbitPreset.CHILL -> "Ruhig"
            OrbitPreset.BALANCED -> "Ausgewogen"
            OrbitPreset.EXTREME -> "Extrem"
        }
    },
    turnEvery = { "$it s pro Runde" },
    turnSpeed = "Rotationstempo",
    orbitDepth = "Abstand",
    room = "Hall",
    roomPreset = {
        when (it) {
            RoomPreset.ROOM -> "Zimmer"
            RoomPreset.STUDIO -> "Studio"
            RoomPreset.BATHROOM -> "Badezimmer"
            RoomPreset.PLATE -> "Plate"
            RoomPreset.HALL -> "Saal"
            RoomPreset.CATHEDRAL -> "Kathedrale"
            RoomPreset.STADIUM -> "Stadion"
            RoomPreset.DREAMY -> "Verträumt"
        }
    },
    amount = "Hallanteil",
    roomSize = "Raumgröße",
    damping = "Dämpfung",
    more = "Mehr",
    preDelay = "Verzögerung",
    lowCut = "Bassabsenkung",
    stereo = "Kopfhörer und Stereo",
    crossfeed = "Kopfhörer-Crossfeed",
    crossfeedNote = "Klingt wie über Lautsprecher",
    crossfeedStrength = {
        when (it) {
            Crossfeed.OFF -> "Aus"
            Crossfeed.SOFT -> "Leicht"
            Crossfeed.MEDIUM -> "Mittel"
            Crossfeed.STRONG -> "Stark"
        }
    },
    width = "Stereobreite",
    balance = "Balance",
    center = "Mitte",
    left = { "Links $it" },
    right = { "Rechts $it" },
    monoBass = "Mono-Bass",
    mono = "Mono",
    swapSides = "Links und rechts tauschen",
    loudness = "Gleichmäßig laut",
    loudnessNote = "Für leises Hören und laute Umgebungen",
    boost = "Anhebung",
    compression = "Kompression",
    keepMix = "Speichern",
    mixName = "Name der Mischung",
    renameMix = "Umbenennen",
    mixChanged = "Geändert",
    undo = "Rückgängig",
    original = "Originalklang",
    hearsOriginal = "Du hörst das Original",
    tryOne = "Unten etwas zum Ausprobieren wählen",
    quick = "Schnellauswahl",
    byHand = "Selbst einstellen",
    allSongs = "Alle Songs",
    thisSong = "Dieser Song",
    saveAsNew = "Als neue Mischung speichern",
    labSwitch = "Audio Lab an",
    others = { "Andere Songs: $it" },
    updateMix = { "„$it“ aktualisieren" },
)

private val GermanSettingStrings = SettingStrings(
    find = "Einstellungen durchsuchen",
    nothingFound = "Diese Einstellung gibt es nicht",
    listening = "Hören",
    look = "Darstellung",
    library = "Bibliothek",
    system = "System",
    autoplay = "Autoplay",
    autoplayNote = "Danach folgen ähnliche Songs",
    evenVolume = "Lautstärke angleichen",
    skipSilence = "Stille überspringen",
    skipFailed = "Nicht abspielbare Songs überspringen",
    skipped = { title -> "„$title“ lässt sich nicht abspielen. Weiter zum nächsten Song." },
    replaced = { title -> "„$title“ gibt es auf YouTube nicht mehr. Eine andere Version wird gespielt." },
    highQuality = "Hohe Qualität",
    dataSaving = "Spart Daten",
    beat = "Im Takt bewegen",
    movingCover = "Bewegtes Cover",
    video = "Musikvideo",
    videoOff = "Aus",
    videoWifi = "Nur WLAN",
    videoAlways = "Immer",
    playerStyle = "Player-Stil",
    playerSquare = "Quadrat",
    playerEdge = "Randlos",
    textSize = "Schriftgröße",
    small = "Klein",
    medium = "Mittel",
    large = "Groß",
    huge = "Riesig",
    softLines = "Entfernte Zeilen unscharf",
    readings = "Aussprache anzeigen",
    sourcesOn = { n -> if (n == 1) "1 Quelle an" else "$n Quellen an" },
    ownOrder = "Meine Reihenfolge entscheidet",
    ownLyrics = "Meine Songtexte",
    tapForLyrics = "Für den Songtext tippen",
    swipeForQueue = "Für die Warteschlange nach oben wischen",
    sampleBefore = "Die letzte Zeile tritt zurück",
    sampleNow = "Die gesungene Zeile sticht hervor",
    sampleNext = "Die nächste wartet darunter",
    glass = "Glas",
    bannerTurns = "Banner von selbst weiterblättern",
    hideExplicit = "Anstößige Songs ausblenden",
    hideAi = "KI-Musik ausblenden",
    ownMusic = "Nur deine Musik",
    withSuggestions = "Deine Musik und Vorschläge",
    sound = GermanSoundStrings,
)

private val GermanScreenStrings = ScreenStrings(
    edit = "Bearbeiten",
    done = "Fertig",
    dragToReorder = "Zum Sortieren ziehen",
    seekBar = "Stelle im Song",
    removeFromPlaylist = "Aus Playlist entfernen",
    newPlaylistWithSong = "Beginnt mit diesem Song",
    sortBy = "Sortieren nach",
    deletePlaylistTitle = "Diese Playlist löschen?",
    deletePlaylistNote = { name -> "„$name“ lässt sich 30 Tage lang wiederherstellen." },
    keepIt = "Behalten",
    deletedLately = "Zuletzt gelöscht",
    deletedNote = "Wird 30 Tage aufbewahrt",
    bringBack = "Wiederherstellen",
    addMusic = "Zur Bibliothek hinzufügen",
    findInLibrary = "In deiner Bibliothek suchen",
    notInLibrary = "Nicht in deiner Bibliothek",
    findOnline = "Online suchen",
    layout = "Ansicht",
    grid = "Raster",
    list = "Liste",
    sortRecent = "Zuletzt",
    sortName = "Name",
    sortNewest = "Neueste",
    sortOwn = "Eigene Folge",
    filterAll = "Alle",
    save = "Speichern",
    removeFromLibrary = "Aus Bibliothek entfernen",
    savedToLibrary = "In deiner Bibliothek gespeichert",
    goneFromLibrary = { count -> if (count == 1) "Aus deiner Bibliothek entfernt" else "$count aus deiner Bibliothek entfernt" },
    chosen = { count -> "$count ausgewählt" },
    totalTime = { minutes -> if (minutes < 60) "$minutes Min." else "${minutes / 60} Std. ${minutes % 60} Min." },
    removeSongsTitle = { count -> if (count == 1) "Diesen Song aus der Playlist entfernen?" else "$count Songs aus der Playlist entfernen?" },
    clearAll = "Alles leeren",
    clearQueueTitle = { count -> if (count == 1) "Den nächsten Song entfernen?" else "Die nächsten $count Songs entfernen?" },
    pinChosen = "Anheften",
    removeChosenTitle = { count -> if (count == 1) "Diesen Eintrag löschen?" else "Diese $count löschen?" },
    removeChosenNote = "Eigene Playlists lassen sich 30 Tage lang wiederherstellen.",
    today = "Heute",
    yesterday = "Gestern",
    thisWeek = "Diese Woche",
    earlier = "Früher",
    startWith = "Fang mit einem davon an",
    ownMusicOnly = "Auf der Startseite nur meine Musik",
    aboutSection = "Info",
    checkNow = "Prüfen",
    lyricsOptions = "Songtext-Optionen",
    lyricsTiming = "Timing",
    openPlayer = "Player öffnen",
    nowPlaying = "Aktuelle Wiedergabe",
    continueListening = "Weiterhören",
    goodMorning = "Guten Morgen",
    goodAfternoon = "Guten Tag",
    goodEvening = "Guten Abend",
    lateNight = "Schon spät",
    quickMix = "Schnellmix",
    randomPlays = "Zufallstreffer",
    youGot = "Es wurde",
    roll = "Würfeln",
    rolling = "Würfle...",
    view = "Ansehen",
    shelfReason = { reason, about ->
        when (reason) {
            ShelfReason.BECAUSE_YOU_LIKE -> "Weil du $about magst"
            ShelfReason.MORE_LIKE -> "Mehr wie $about"
            ShelfReason.YOUR_GENRE -> "Weil du $about hörst"
            ShelfReason.NEW_GENRE -> "Probier mal $about"
            ShelfReason.NEW_FROM_ARTISTS -> "Neues von deinen Künstlern"
        }
    },
    settings = GermanSettingStrings,
    profile = GermanProfileStrings,
)

val GermanStrings = NatkiStrings(
    navHome = "Start",
    navSearch = "Suche",
    navLibrary = "Bibliothek",
    navSettings = "Einstellungen",
    unknownArtist = "Unbekannter Künstler",
    retry = "Erneut versuchen",
    close = "Schließen",
    cancel = "Abbrechen",
    create = "Erstellen",
    clear = "Leeren",
    delete = "Löschen",
    copy = "Kopieren",
    share = "Teilen",
    later = "Später",
    install = "Installieren",
    play = "Abspielen",
    pause = "Pause",
    next = "Weiter",
    previous = "Zurück",
    repeat = "Wiederholen",
    repeatOne = "Einen Song wiederholen",
    repeatOff = "Nicht wiederholen",
    shuffle = "Zufall",
    like = "Gefällt mir",
    unlike = "Gefällt mir nicht mehr",
    addToPlaylist = "Zur Playlist",
    playNext = "Als Nächstes spielen",
    addToQueue = "Zur Warteschlange",
    moreOptions = "Mehr Optionen",
    addedToLiked = "Zu den Lieblingssongs hinzugefügt",
    removedFromLiked = "Aus den Lieblingssongs entfernt",
    addedToPlaylist = "Zur Playlist hinzugefügt",
    alreadyInPlaylist = "Schon in der Playlist",
    addedToQueue = "Zur Warteschlange hinzugefügt",
    willPlayNext = "Wird als Nächstes gespielt",
    playlistCreated = { name -> "Playlist „$name“ erstellt" },
    playlistDeleted = "Playlist gelöscht",
    saveQueueAsPlaylist = "Als Playlist speichern",
    saveQueueTitle = "Warteschlange als Playlist speichern",
    queueSavedPlaylist = { name, count -> "${songs(count)} in „$name“ gespeichert" },
    queueDefaultName = { title -> if (title.isBlank()) "Mix aus der Warteschlange" else "$title Mix" },
    songsCount = { n -> songs(n) },

    recentlyPlayed = "Zuletzt gespielt",
    homeLoadErrorTitle = "Empfehlungen ließen sich nicht laden",
    homeLoadErrorFallback = "Prüfe deine Verbindung und versuch es noch einmal.",
    homeEmptyTitle = "Noch nichts zu sehen",
    homeEmptyHint = "Versuch es noch einmal oder blende Vorschläge in den Einstellungen aus, dann zeigt die Startseite nur deine Musik.",
    pinnedLabel = "Angeheftet",

    searchScopeSongs = "Songs",
    searchScopePlaylists = "Playlists",
    searchScopeAlbums = "Alben",
    recentSearchesTitle = "Letzte Suchen",
    searchPlaceholder = "Songs, Alben oder YouTube-Link",
    searchEmptyIdle = "Suche Songs und Playlists oder füge einen YouTube-Link ein",
    searchNothingFound = "Nichts gefunden. Versuch es mit weniger oder anderen Wörtern.",
    searchErrorFallback = "Suche fehlgeschlagen. Versuch es noch einmal.",
    searchMoreError = "Weitere Ergebnisse wurden nicht geladen.",

    back = "Zurück",
    playAll = "Abspielen",
    pinToHome = "An Startseite anheften",
    unpinFromHome = "Von Startseite lösen",
    renamePlaylist = "Playlist umbenennen",
    filterTracksPlaceholder = "Songs filtern",
    sortDefault = "Standard",
    sortTitle = "Titel",
    sortArtist = "Künstler",
    sortDuration = "Dauer",
    collectionEmpty = "Hier sind noch keine Songs.",
    collectionLoadError = "Diese Sammlung ließ sich nicht laden.",
    moreSongsError = "Die übrigen Songs wurden nicht geladen.",
    playlistRenamed = "Playlist umbenannt",
    playlistPinned = "An Startseite angeheftet",
    playlistUnpinned = "Von der Startseite entfernt",
    removedFromPlaylist = "Aus der Playlist entfernt",

    libraryTitle = "Bibliothek",
    filterLiked = "Lieblingssongs",
    filterPlaylists = "Playlists",
    downloads = GermanDownloadStrings,
    importLink = GermanImportStrings,
    devices = GermanDeviceStrings,
    accounts = GermanAccountStrings,
    guide = GermanGuideStrings,
    people = GermanPeopleStrings,
    own = GermanOwnStrings,
    phone = GermanPhoneStrings,
    screens = GermanScreenStrings,
    filterHistory = "Verlauf",
    newPlaylist = "Neue Playlist",
    playlistNamePlaceholder = "Name der Playlist",
    emptyLikedHint = "Songs, die dir gefallen, erscheinen sofort hier.",
    emptyHistoryTitle = "Noch nichts gespielt",
    emptyPlaylistsTitle = "Noch keine Playlists",
    deletePlaylistAction = "Playlist löschen",

    lyrics = "Songtext",
    queue = "Warteschlange",
    sleepTimer = "Sleeptimer",
    pasteLyrics = "Songtext einfügen",
    pasteLyricsHint = "LRC mit Zeitangaben oder einfachen Text einfügen",
    saveLyrics = "Speichern",
    resetLyrics = "Zurücksetzen",
    lyricsSaved = "Eigener Songtext gespeichert",
    lyricsCleared = "Eigener Songtext entfernt",
    lyricsOffsetLabel = { ms -> String.format(Locale.GERMANY, "%s%.2f s", if (ms > 0L) "+" else "", ms / 1000.0) },
    lyricsProviderAuto = "Automatisch",
    lyricsSourceLabel = "Songtext-Quelle",
    importLyricsFile = "Datei importieren",
    importLyricsUrl = "URL importieren",
    lyricsUrlPlaceholder = "https://example.com/song.lrc",
    importAction = "Importieren",
    lyricsImportFailed = "Songtext ließ sich nicht importieren. Prüfe die Datei oder die URL.",
    lyricsUrlInvalid = "Gib eine gültige HTTP- oder HTTPS-URL ein.",
    jumpToCurrentLine = "Zur aktuellen Zeile",
    focusMode = "Fokus",
    focusTitle = "Fokuszeit",
    focusPreset25 = "25 Min.",
    focusPreset50 = "50 Min.",
    focusPreset5 = "5 Min.",
    focusStart = "Starten",
    focusPause = "Pause",
    focusReset = "Zurücksetzen",
    focusAutoPause = "Am Ende pausieren",
    focusAutoPauseDesc = "Hält die Musik an, wenn die Zeit um ist",
    focusSessionsDone = { n -> if (n == 1) "1 Fokuszeit geschafft" else "$n Fokuszeiten geschafft" },
    focusSessionCompleted = "Fokuszeit geschafft.",
    noLyricsAvailable = "Kein Songtext für diesen Song.",
    audioServiceStarting = "Die Wiedergabe startet gerade. Tippe noch einmal auf Abspielen.",
    playbackFailedFallback = "Wiedergabe fehlgeschlagen. Prüfe deine Verbindung oder versuch einen anderen Song.",
    upNextSection = "Als Nächstes",
    queueEmpty = "Keine weiteren Songs in der Warteschlange.",
    moveUp = "Nach oben",
    moveDown = "Nach unten",
    sleepOff = "Aus",
    sleep15Min = "15 Min.",
    sleep30Min = "30 Min.",
    sleep45Min = "45 Min.",
    sleep60Min = "60 Min.",
    sleepEndOfTrack = "Ende des Songs",
    sleepTimerSet = { label -> "Sleeptimer gestellt: $label" },
    sleepTimerCleared = "Sleeptimer ausgeschaltet",
    sleepRemainingLabel = { time -> "Stoppt in $time" },

    streamErrBotCheck = { secs, bothBlocked ->
        val wait = if (secs != null) " Warte $secs s." else ""
        if (bothBlocked) {
            "YouTube hat IPv4 und IPv6 blockiert.$wait Setze die Sitzung zurück oder wechsle das Netz."
        } else {
            "YouTube will diese Anfrage prüfen.$wait Wechsle zu IPv4 oder versuch es gleich noch einmal."
        }
    },
    streamErrRateLimited = { secs ->
        if (secs != null) {
            "YouTube bittet um etwas Geduld. Warte $secs s und versuch es noch einmal."
        } else {
            "YouTube bittet um etwas Geduld. Wechsle den IP-Modus oder versuch es gleich noch einmal."
        }
    },
    streamErrAuthExpired = "Die YouTube-Sitzung ist abgelaufen. Setze sie zurück und versuch es noch einmal.",
    streamErrRestricted = "Dieser Song verlangt eine Anmeldung oder ist altersbeschränkt.",
    streamErrUnavailable = "Dieser Song ist in deiner Region nicht verfügbar oder nicht abspielbar.",
    streamErrCdnForbidden = { secs ->
        if (secs != null) {
            "Die Wiedergabe brach ab. Warte $secs s und versuch es noch einmal."
        } else {
            "Der Server hat die Wiedergabe blockiert. Wechsle zu IPv4 oder versuch es noch einmal."
        }
    },
    streamErrNetwork = "Netzwerkfehler. Prüfe deine Verbindung und versuch es noch einmal.",
    streamErrOther = "Dieser Song lässt sich gerade nicht abspielen.",
    actionSwitchIpv4 = "Zu IPv4",
    actionResetSession = "Sitzung zurücksetzen",

    settingsTitle = "Einstellungen",
    settingsPlaybackSection = "Wiedergabe",
    highQualityAudio = "Hohe Audioqualität",
    highQualityAudioDesc = "Klingt besser, braucht mehr Daten",
    settingsAppearanceSection = "Aussehen",
    languageLabel = "Sprache",
    coverAccentLabel = "Akzentfarbe vom Cover",
    reduceMotionLabel = "Weniger Bewegung",
    settingsNetworkSection = "Verbindung",
    ipFamilyLabel = "IP-Version",
    ipAuto = "Automatisch",
    ipV4 = "IPv4",
    ipV6 = "IPv6",
    ipFamilyUpdated = { label -> "Netzwerkmodus: $label" },
    ipFamilyFailed = "Die IP-Version ließ sich nicht ändern.",
    resetSessionTitle = "YouTube-Sitzung",
    resetSessionDesc = "Hilft, wenn Songs nicht abspielen",
    resetSessionAction = "Zurücksetzen",
    sessionResetDone = "YouTube-Sitzung zurückgesetzt",
    settingsUpdatesSection = "Updates",
    installedVersionLabel = { v -> "Installiert: $v" },
    includeBetaLabel = "Beta-Updates einschließen",
    includeBetaDesc = "Frühe Versionen, vor allen anderen",
    checkForUpdates = "Nach Updates suchen",
    checkingUpdates = "Suche auf GitHub Releases...",
    upToDate = { v -> "Aktuell: $v" },
    updateAvailable = { tag -> "Update verfügbar: $tag" },
    downloadingProgress = { pct -> "Herunterladen: $pct %" },
    downloadingLabel = "Herunterladen...",
    readyToInstall = { tag -> "$tag ist bereit zur Installation" },
    updateNow = "Jetzt aktualisieren",
    updateCheckFailed = "Die Suche nach Updates ist fehlgeschlagen.",
    notSaved = "Nicht gespeichert, der Speicher ist voll.",
    updateDownloadFailed = "Das Update ließ sich nicht herunterladen.",
    unknownSourcesHint = "Erlaube Natki, unbekannte Apps zu installieren, und tippe dann noch einmal auf Installieren.",
    settingsDiagnosticsSection = "Diagnose",
    crashCapturedSummary = { n -> "Absturzbericht gespeichert · $n Einträge" },
    logsRecordedSummary = { n -> "$n Einträge, vertrauliche Daten entfernt" },
    aboutTitle = "Natki Mobile",

    diagnosticsTitle = "Diagnose",
    diagnosticsSubtitle = { shown, total -> "$shown von $total Einträgen · vertrauliche Daten entfernt" },
    filterAll = "Alle",
    filterErrors = "Fehler",
    filterPlayback = "Wiedergabe",
    filterCore = "Kern",
    filterUpdate = "Update",
    filterCrash = "Absturz",
    crashBannerExpanded = "Letzter Absturzbericht. Zum Einklappen tippen.",
    crashBannerCollapsed = "Absturz aus einer früheren Sitzung. Zum Ansehen tippen.",
    noMatchingLogs = "Noch keine passenden Einträge.",
    logsCopied = "Diagnose kopiert",
    logsCleared = "Einträge gelöscht",
    logsShareFailed = { msg -> "Einträge ließen sich nicht teilen: $msg" },
    shareDiagnosticsTitle = "Diagnose teilen",
)
