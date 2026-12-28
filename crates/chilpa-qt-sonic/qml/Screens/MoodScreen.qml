import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sonic
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Patterns"
import "../Components"
import "../Patterns"

// A mood opened, by its key, or what sounds like a track, by its id. Its
// tracks are the ones it had when it was opened: only what the listener takes
// out leaves it while they look.
Item {
    id: page
    clip: true
    readonly property alias scrollView: trackList.rows

    // Its own route's, not the window's: while it leaves, the window is
    // already somewhere else.
    property int track: parent?.routeId || 0
    property string key: parent?.routeKey || ""
    readonly property bool like: track > 0
    readonly property var said: JSON.parse(mood.head || "{}")
    readonly property bool read: said.count !== undefined
    readonly property bool some: (said.count || 0) > 0
    readonly property var covers: said.covers || []
    readonly property string moodName: I18n.tr(said.title || "", I18n.rev)
    readonly property string name: !read || said.gone ? "" : like ? I18n.trArgs("Like {}", [said.title], I18n.rev) : moodName
    readonly property string nothing: mood.failed ? I18n.tr("Couldn't load your moods.", I18n.rev)
        : !read || some ? "" : said.gone ? I18n.tr("This track is no longer in your library.", I18n.rev)
        : like ? I18n.tr("Nothing in your library sounds close enough yet.", I18n.rev) : I18n.tr("Not enough tracks yet", I18n.rev)
    readonly property bool contrasted: SettingsModel.albumHeader !== "off" && covers.length > 0 && !Theme.ambient

    // What was done last, and whether it can be taken back.
    property string notice
    property bool undoable: false
    function say(text, back) { notice = text; undoable = back === true }

    // The header grows when the mood is read, and the view moves where it
    // begins on its own after that. One at its top stays there; one that was
    // moved, by hand or by Back, is left alone.
    property bool atTop: true
    property bool landing: false
    readonly property real intro: trackList.introHeight
    onIntroChanged: settle()
    function settle() { if (atTop) { landing = true; Qt.callLater(land) } }
    function land() { trackList.rows.forceLayout(); trackList.rows.positionViewAtBeginning(); atTop = true; landing = false }
    Connections {
        target: trackList.rows
        function onOriginYChanged() { page.settle() }
        function onContentYChanged() { if (!page.landing) page.atTop = trackList.rows.contentY <= trackList.rows.originY + 1 } // derived: less than a pixel off is the top
    }

    property bool made: false
    function load() { if (made && (track > 0 || key !== "")) { say(""); mood.load(track, key) } }
    Component.onCompleted: { made = true; load() }
    Component.onDestruction: mood.leave()
    onTrackChanged: load()
    onKeyChanged: load()

    MoodPage {
        id: mood
        objectName: "moodPage"
        onRejected: title => page.say(I18n.trArgs("“{}” won't show up in {} again", [title, page.moodName], I18n.rev), true)
        onRefused: reason => page.say([I18n.tr("That change couldn't be saved.", I18n.rev), reason].join(" ").trim())
        onKept: page.say(I18n.trArgs("Kept as the tag “{}”.", [page.moodName], I18n.rev))
        onSaved: playlist => { Playlists.refresh(); Navigation.go("playlist", playlist) }
    }
    TrackListModel {
        id: tracks
        objectName: "moodTracks"
        kind: "mood"
        albumId: page.track
        key: page.key
        filterRev: mood.changed
        playingPath: Player.path
    }
    AlbumHeaderBackground {
        width: page.width
        y: trackList.rows.headerItem ? trackList.rows.headerItem.y - trackList.rows.contentY : 0
        height: Metrics.contentTop + hero.height + Metrics.gap16
        art: page.covers.length > 0 ? page.covers[0] : ""
        mode: SettingsModel.albumHeader
    }
    PageSkeleton { objectName: "moodSkeleton"; visible: !page.read && !mood.failed }

    Column {
        id: column
        parent: trackList.rows.headerItem || page
        visible: page.read || mood.failed
        y: Metrics.contentTop
        width: trackList.width
        spacing: Metrics.gap16

        PlaylistHeader {
            id: hero
            objectName: "moodHero"
            width: parent.width
            name: page.name
            sourceName: I18n.tr("Moods", I18n.rev)
            covers: page.covers
            meta: !page.some ? "" : [tracks.summary, I18n.trCount("{} artist", "{} artists", page.said.artists, I18n.rev)].filter(part => part !== "").join(" · ")
            canPlay: page.some
            contrasted: page.contrasted
            onPlay: mood.play(false)
            onShuffle: mood.play(true)
            onContext: (left, top) => { const at = hero.mapToItem(page, left, top); actions.show(at.x, at.y) }
        }
        Rectangle { width: parent.width; height: 1; color: Theme.color.strokeHairline }
        Flow {
            visible: page.some
            width: parent.width
            spacing: Metrics.gap8
            PillButton { objectName: "moodSave"; maximumWidth: column.width; glyph: Lucide.save; iconFamily: Lucide.font; text: I18n.tr("Save as playlist…", I18n.rev); onClicked: naming.need().ask(page.name) }
            PillButton { objectName: "moodTag"; maximumWidth: column.width; visible: !page.like; glyph: Icons.tag; text: I18n.tr("Keep as tag", I18n.rev); onClicked: mood.keepAsTag() }
        }
        Text {
            objectName: "moodNothing"
            visible: page.nothing !== ""
            width: parent.width
            text: page.nothing
            wrapMode: Text.WordWrap
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
        PillButton { objectName: "moodRetry"; visible: mood.failed; text: I18n.tr("Try again", I18n.rev); onClicked: page.load() }
    }

    TrackList {
        id: trackList
        objectName: "moodList"
        anchors.fill: parent
        anchors.leftMargin: Metrics.contentX
        anchors.rightMargin: Metrics.contentX
        scrollbarOverlay: page
        scrollbarEdge: page.width - Metrics.contentX - Metrics.gap12
        scrollGutter: 0
        introHeight: column.y + column.height + Metrics.gap16
        bottomInset: Metrics.contentBottom
        header: tracks.count > 0
        model: tracks
        sortable: false
        rowAction: page.like ? null : ({ text: I18n.tr("Not this one", I18n.rev), glyph: Icons.x })
        rowNote: track => { const copies = mood.copies(track); return copies > 1 ? I18n.trCount("{} copy", "{} copies", copies, I18n.rev) : "" }
        onRowActed: row => mood.reject(row)
    }
    UndoLine {
        objectName: "moodUndo"
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: Metrics.contentBottom
        width: Math.min(page.width - Metrics.contentHorizontalMargins, Metrics.linkModal)
        text: page.notice
        undoable: page.undoable
        onUndo: { page.say(""); mood.undo() }
        onDismissed: page.say("")
    }

    QueueMenu { id: actions; model: tracks; laterLabel: page.name }
    Deferred { id: naming; sourceComponent: SaveMood { onSaved: name => mood.savePlaylist(name) } }
}
