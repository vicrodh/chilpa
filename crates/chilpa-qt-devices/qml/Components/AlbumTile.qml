// hot-path: one per card of the device and sync grids, recycled while they scroll.
import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// A card of the player or of a selection: the cover the player shows, or the
// kind's glyph, and a mark instead when the player will show none; a check
// over the cover for what can be chosen; the title, what it holds and where
// it came from. The cover opens what it holds; the check marks it.
Item {
    id: tile
    property string title
    property string detail
    property string art
    property string glyph: Icons.disc
    // "none" when the player shows this album without a cover.
    property string cover
    property string tag
    property bool checkable: false
    // What the player may stage for removal; files this computer synced never are.
    property bool stageable: false
    property bool checked: false
    // What checking does, said to assistive tech; Sync names it, as there the check syncs.
    property string checkName
    property bool openable: false
    property bool busy: false
    readonly property bool bare: cover === "none"
    readonly property bool canCheck: checkable && stageable
    signal opened()
    signal toggled()
    implicitHeight: width + DeviceLayout.tileText
    activeFocusOnTab: openable || canCheck
    Accessible.role: Accessible.Button
    Accessible.name: tag === "" ? title : title + ", " + tag
    Accessible.checkable: canCheck
    Accessible.checked: canCheck && checked
    Accessible.description: canCheck ? checkName : ""
    Accessible.onPressAction: tile.activate(false)
    Accessible.onToggleAction: tile.activate(true)
    // Enter and the press action open; Space and the toggle action check. A card
    // that does only one of the two does it with any of them.
    function activate(check) {
        if (busy) return
        if (openable && !(check && canCheck)) opened()
        else if (canCheck) toggled()
    }
    Keys.onPressed: (event) => {
        if (event.isAutoRepeat || (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter)) return
        tile.activate(event.key === Qt.Key_Space)
        event.accepted = true
    }

    ArtTile {
        id: picture
        width: tile.width
        height: tile.width
        radius: Metrics.radiusCard
        source: tile.bare ? "" : tile.art
        fallbackGlyph: tile.bare ? "" : tile.glyph
    }
    Column {
        objectName: "deviceNoCover"
        visible: tile.bare
        anchors.centerIn: picture
        width: picture.width - Metrics.gap20
        spacing: Metrics.gap8
        Icon { anchors.horizontalCenter: parent.horizontalCenter; glyph: Icons.disc; size: Metrics.iconPlay; color: Theme.color.textSecondary }
        Text { width: parent.width; horizontalAlignment: Text.AlignHCenter; wrapMode: Text.WordWrap; text: I18n.tr("No cover on the player", I18n.rev); font.capitalization: Font.AllUppercase; font.pointSize: Type.micro; font.weight: Type.semibold; font.letterSpacing: Type.labelTracking; color: Theme.color.textSecondary }
    }
    MouseArea {
        anchors.fill: picture
        enabled: !tile.busy && (tile.openable || tile.canCheck)
        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: tile.activate(false)
    }
    Rectangle {
        objectName: "deviceTileCheck"
        visible: tile.canCheck
        x: Metrics.overlayPad
        y: Metrics.overlayPad
        width: Metrics.overlayCheck
        height: Metrics.overlayCheck
        radius: width / 2 // derived: a round check
        color: tile.checked ? Theme.color.accent : Theme.color.overlayButton
        opacity: tile.busy ? Metrics.disabledOpacity : 1
        border.width: tile.checked ? 0 : Metrics.cardRing
        border.color: Theme.color.overlayInk
        Icon { anchors.centerIn: parent; visible: tile.checked; glyph: Icons.check; size: Metrics.iconSm; color: Theme.color.textOnAccent }
        MouseArea { anchors.fill: parent; enabled: !tile.busy; cursorShape: Qt.PointingHandCursor; onClicked: tile.toggled() }
    }
    Column {
        y: picture.height + Metrics.gap6
        width: tile.width
        spacing: Metrics.hairline
        Text { objectName: "deviceTileTitle"; width: parent.width; text: tile.title; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; font.weight: Type.medium; color: Theme.color.textPrimary }
        Text { objectName: "deviceTileDetail"; width: parent.width; visible: text !== ""; text: tile.detail; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.meta; color: Theme.color.textSecondary }
        OriginTag { width: parent.width; tag: tile.tag }
    }
    FocusRing { control: tile }
}
