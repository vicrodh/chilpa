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
    property bool checked: false
    property bool openable: false
    property bool busy: false
    readonly property bool bare: cover === "none"
    signal opened()
    signal toggled()
    implicitHeight: width + DeviceLayout.tileText
    activeFocusOnTab: openable || checkable
    Accessible.role: Accessible.Button
    Accessible.name: title
    Keys.onPressed: (event) => {
        if (tile.busy || event.isAutoRepeat || (event.key !== Qt.Key_Space && event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter)) return
        if (tile.openable) tile.opened(); else if (tile.checkable) tile.toggled()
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
        enabled: !tile.busy && (tile.openable || tile.checkable)
        cursorShape: enabled ? Qt.PointingHandCursor : Qt.ArrowCursor
        onClicked: { if (tile.openable) tile.opened(); else tile.toggled() }
    }
    Rectangle {
        objectName: "deviceTileCheck"
        visible: tile.checkable
        x: Metrics.overlayPad
        y: Metrics.overlayPad
        width: Metrics.overlayCheck
        height: Metrics.overlayCheck
        radius: width / 2 // derived: a round check
        color: tile.checked ? Theme.color.accent : Theme.color.overlayButton
        border.width: tile.checked ? 0 : Metrics.cardRing
        border.color: Theme.color.overlayInk
        Icon { anchors.centerIn: parent; visible: tile.checked; glyph: Icons.check; size: Metrics.iconSm; color: Theme.color.textOnAccent }
        MouseArea { anchors.fill: parent; enabled: !tile.busy; cursorShape: Qt.PointingHandCursor; onClicked: tile.toggled() }
    }
    Column {
        y: picture.height + Metrics.gap6
        width: tile.width
        spacing: Metrics.hairline
        Text { width: parent.width; text: tile.title; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; font.weight: Type.medium; color: Theme.color.textPrimary }
        Text { width: parent.width; visible: text !== ""; text: tile.detail; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.meta; color: Theme.color.textSecondary }
        OriginTag { width: parent.width; tag: tile.tag }
    }
    FocusRing { control: tile }
}
