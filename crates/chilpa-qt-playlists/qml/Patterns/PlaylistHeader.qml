import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// A playlist of the library, headed as a source's playlist is
// (SourcePageHeader): its cover or a mosaic of four, where it lives, its
// name, what it holds and what it says of itself, then play, shuffle, the
// listener's marks, choosing tracks and its actions. Every playlist reads
// the same, whichever source keeps it.
Item {
    id: header
    property string name
    property string sourceName
    property url sourceIcon
    property var covers: []
    property string meta
    property string description
    property string markKey
    property bool canPlay: true
    property bool canSelect: false
    property bool selecting: false
    property bool contrasted: false
    // What stands for the covers when whoever uses it draws its own.
    property Component art: null
    property string actionsTip: I18n.tr("Queue and playlist actions", I18n.rev)
    signal play()
    signal shuffle()
    signal selectToggle()
    signal context(real left, real top)
    // Whether its cover can be chosen here: a right click on it, or its
    // button, asks for the cover's menu where the pointer is.
    property bool coverEditable: false
    signal artworkMenu(real left, real top)

    readonly property color ink: contrasted ? Theme.color.backdropText : Theme.color.textSecondary
    readonly property string tone: contrasted ? "overlay" : "secondary"
    property bool expanded: false
    implicitHeight: Math.max(cover.height, body.height)

    // One cover whole, or a mosaic of four once there are two.
    Item {
        id: cover
        objectName: "playlistHeaderCover"
        width: Math.min(Metrics.heroArt, header.width / 3); height: width // derived: keep room for the text on narrow windows
        readonly property bool mosaic: !header.art && header.covers.length > 1
        // Tab reaches the cover, as a device's picture, and its button shows with it.
        activeFocusOnTab: header.coverEditable
        readonly property real radius: Metrics.radiusCard
        Accessible.role: header.coverEditable ? Accessible.Button : Accessible.Graphic
        Accessible.name: I18n.tr("Cover", I18n.rev)
        Accessible.onPressAction: cover.offer()
        Keys.onPressed: event => {
            const asked = [Qt.Key_Space, Qt.Key_Return, Qt.Key_Enter, Qt.Key_Menu].includes(event.key) || event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)
            if (event.isAutoRepeat || !asked) return
            cover.offer()
            event.accepted = true
        }
        function offer() {
            if (!header.coverEditable) return
            const at = coverButton.mapToItem(header, 0, coverButton.height + Metrics.gap4)
            header.artworkMenu(at.x, at.y)
        }
        ArtTile { anchors.fill: parent; visible: !header.art && !cover.mosaic; radius: Metrics.radiusCard; source: header.covers.length === 1 ? header.covers[0] : "" }
        Grid {
            anchors.fill: parent
            visible: cover.mosaic
            columns: 2
            Repeater {
                model: cover.mosaic ? 4 : 0
                ArtTile {
                    required property int index
                    width: cover.width / 2; height: width // derived: two to a side
                    radius: 0
                    tint: index
                    source: header.covers[index] || ""
                }
            }
        }
        Loader { anchors.fill: parent; active: header.art !== null; sourceComponent: header.art }
        HoverHandler { id: coverHover; enabled: header.coverEditable }
        TapHandler { enabled: header.coverEditable; acceptedButtons: Qt.RightButton; onTapped: point => { const at = cover.mapToItem(header, point.position.x, point.position.y); header.artworkMenu(at.x, at.y) } }
        IconButton {
            id: coverButton; objectName: "playlistCoverButton"
            anchors { right: parent.right; top: parent.top; margins: Metrics.gap8 }
            visible: header.coverEditable && (coverHover.hovered || cover.activeFocus)
            round: true; tone: "overlay"; glyph: Icons.pencil; tip: I18n.tr("Cover", I18n.rev)
            onClicked: cover.offer()
        }
        // On its own edge: the list the header scrolls in clips what is outside.
        FocusRing { z: 1 }
    }
    Column {
        id: body
        anchors.left: cover.right; anchors.leftMargin: Metrics.heroGap; anchors.right: parent.right
        spacing: Metrics.gap8
        Row {
            spacing: Metrics.gap6
            SourceIcon { visible: header.sourceIcon.toString() !== ""; sourceInfo: ({icon: header.sourceIcon.toString()}) }
            Text { text: header.sourceName; textFormat: Text.PlainText; color: header.ink; font.pointSize: Type.meta }
        }
        Text { width: parent.width; text: header.name; textFormat: Text.PlainText; wrapMode: Text.Wrap; font.pointSize: Type.display; font.weight: Type.bold; color: header.contrasted ? Theme.color.backdropText : Theme.color.textPrimary }
        Text { width: parent.width; text: header.meta; wrapMode: Text.Wrap; font.pointSize: Type.meta; color: header.ink }
        FontMetrics { id: descriptionFont; font: description.font }
        Text {
            id: description
            objectName: "playlistHeaderDescription"
            width: parent.width
            height: header.expanded ? implicitHeight : Math.min(implicitHeight, descriptionFont.height * 3) // derived: three lines until it is opened
            clip: true
            visible: header.description !== ""
            text: header.description; textFormat: Text.PlainText; wrapMode: Text.WordWrap
            font.pointSize: Type.body; color: header.ink
        }
        PillButton { visible: !header.expanded && description.implicitHeight > description.height; text: I18n.tr("Read more", I18n.rev); kind: header.contrasted ? "backdrop" : "ghost"; onClicked: header.expanded = true }
        Flow {
            width: parent.width; spacing: Metrics.gap8
            PillButton { objectName: "playlistPlay"; visible: header.canPlay; text: I18n.tr("Play", I18n.rev); kind: "primary"; glyph: Icons.playerPlayFilled; filled: true; onClicked: header.play() }
            IconButton { objectName: "playlistShuffle"; visible: header.canPlay; round: true; tone: header.tone; glyph: Icons.arrowsShuffle; tip: I18n.tr("Shuffle", I18n.rev); onClicked: header.shuffle() }
            MarkButtons { visible: header.markKey !== ""; kind: "playlist"; key: header.markKey; contrasted: header.contrasted }
            IconButton { visible: header.canSelect; round: true; tone: header.tone; glyph: Icons.checkbox; checked: header.selecting; tip: header.selecting ? I18n.tr("Finish selecting", I18n.rev) : I18n.tr("Select tracks", I18n.rev); onClicked: header.selectToggle() }
            IconButton {
                id: actions; objectName: "playlistActions"; round: true; tone: header.tone; glyph: Icons.dots; tip: header.actionsTip
                onClicked: { const at = actions.mapToItem(header, actions.width - Metrics.menuWidth, actions.height + Metrics.gap4); header.context(at.x, at.y) }
            }
        }
    }
}
