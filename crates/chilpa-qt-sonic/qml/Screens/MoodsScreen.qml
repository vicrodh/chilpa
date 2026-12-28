import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sonic
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// The library by how it sounds. What the page shows when it opens it goes on
// showing: only the line that says how it goes moves, and a mood without
// music fills when it has some.
Flickable {
    id: page
    readonly property Flickable scrollView: page
    property int visit: -1
    property bool read: false
    property bool failed: false
    property var moods: []
    property var seeds: []
    readonly property var doc: JSON.parse(Moods.face || "{}")
    readonly property string face: doc.face || ""
    // A question is asked over the page it was asked from.
    readonly property bool off: !doc.on && ["off", "confirming"].includes(face)
    readonly property bool filled: moods.some(card => card.enough)
    readonly property bool bare: face === "empty" || ["unavailable", "offline"].includes(face) && !filled

    function load() { read = false; failed = false; visit = Moods.open() }
    function put(cards) { moods = moods.map(shown => cards.find(card => card.key === shown.key) || shown) }

    contentWidth: width
    contentHeight: column.y + column.height + Metrics.contentBottom
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ViewportScrollBar { bottomClearance: Metrics.floatingPlayerClearance }

    Component.onCompleted: load()
    Component.onDestruction: Moods.leave(visit)
    Connections {
        target: Moods
        function onArrived(visit, moods, seeds) {
            if (visit !== page.visit) return
            page.moods = JSON.parse(moods)
            page.seeds = JSON.parse(seeds)
            page.read = true
        }
        function onFailed(visit) { if (visit === page.visit) page.failed = true }
        function onFilled(visit, moods, seeds) {
            if (visit !== page.visit) return
            const cards = JSON.parse(moods), found = JSON.parse(seeds)
            if (cards.length > 0) page.put(cards)
            if (page.seeds.length === 0 && found.length > 0) page.seeds = found
        }
    }
    MoodsWatch {}

    Column {
        id: column
        x: Metrics.contentX
        y: Metrics.contentTop
        width: page.width - Metrics.contentHorizontalMargins
        spacing: Metrics.gap24

        ScreenHead {
            width: parent.width
            title: I18n.tr("Moods", I18n.rev)
            IconButton { objectName: "moodsSettings"; round: true; glyph: Icons.settings; tip: I18n.tr("Moods settings", I18n.rev); onClicked: Navigation.goKey("settings", "moods") }
        }
        FirstRun {
            objectName: "moodsFirstRun"
            width: parent.width
            visible: page.off
            played: page.doc.tracks ? page.doc.tracks.played : 0
            action: I18n.tr("Turn on Moods", I18n.rev)
            onPressed: Moods.act("ask")
        }
        ProgressLine {
            objectName: "moodsLine"
            width: parent.width
            visible: implicitHeight > 0
            said: page.doc.line || ({})
            working: Moods.working
            primary: !page.filled
            onPressed: act => Moods.act(act)
        }
        PillButton {
            objectName: "moodsAddFolder"
            visible: page.face === "empty"
            kind: "primary"
            text: I18n.tr("Add a folder", I18n.rev)
            onClicked: Navigation.go("libraryFolders", 0)
        }
        ShelfSkeleton { objectName: "moodsSkeleton"; visible: !page.read && !page.failed && !page.bare; width: parent.width; oneRow: true }
        Column {
            visible: page.failed
            width: parent.width
            spacing: Metrics.gap12
            Text { objectName: "moodsFailed"; width: parent.width; text: I18n.tr("Couldn't load your moods.", I18n.rev); wrapMode: Text.WordWrap; font.pointSize: Type.body; color: Theme.color.textPrimary }
            PillButton { objectName: "moodsRetry"; text: I18n.tr("Try again", I18n.rev); onClicked: page.load() }
        }
        MoodShelf {
            objectName: "moodShelf"
            width: parent.width
            visible: page.read && !page.bare
            moods: page.moods
            waiting: page.off ? "" : I18n.tr("Not enough tracks yet", I18n.rev)
            onOpened: key => Navigation.goKey("mood", key)
            onPlayed: key => Moods.play(0, key)
        }
        LikeShelf {
            objectName: "likeShelf"
            width: parent.width
            visible: page.read && page.seeds.length > 0
            seeds: page.seeds
            onOpened: track => Navigation.go("mood", track)
            onPlayed: track => Moods.play(track, "")
        }
    }
}
