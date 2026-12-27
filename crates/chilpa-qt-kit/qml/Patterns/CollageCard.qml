import QtQuick
import app.chilpa.kit
import "../Theme"
import "../Primitives"
import "../Components"

// A mix as a card: one cover or a mosaic of four, its name, a line under it,
// and Play over the cover while the pointer or the keyboard is on the card.
// Tab stops on it once: Enter opens it and Space plays it. With nothing to
// play, Space is not the card's and goes on to whoever has a use for it.
Item {
    id: card

    property string name
    property string detail
    // Paths of covers on disk. Fewer than four show the first one whole.
    property var covers: []
    property string glyph: Icons.playlist
    property bool canPlay: true
    signal opened()
    signal played()

    implicitWidth: CardLayout.cardWidth
    implicitHeight: width + Metrics.cardTextGap + Metrics.cardTextHeight

    activeFocusOnTab: true
    Accessible.role: Accessible.Button
    Accessible.name: card.detail === "" ? card.name : card.name + ", " + card.detail
    Accessible.focusable: true
    Accessible.onPressAction: card.opened()
    Keys.onPressed: (event) => {
        const plays = event.key === Qt.Key_Space
        if (plays ? !card.canPlay : event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter)
            return
        event.accepted = true
        // Held, it presses once and keeps what it repeats.
        if (event.isAutoRepeat)
            return
        if (plays)
            card.played()
        else
            card.opened()
    }

    HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: card.opened() }

    CoverCollage {
        id: cover
        objectName: "collageCardCover"
        width: card.width; height: width
        radius: Metrics.radiusCard
        covers: card.covers
    }
    Rectangle {
        objectName: "collageCardEmpty"
        anchors.fill: cover
        visible: card.covers.length === 0
        radius: Metrics.radiusCard
        color: Theme.color.fillField
        Icon { anchors.centerIn: parent; glyph: card.glyph; size: Metrics.iconPlay; color: Theme.color.textSecondary }
    }

    Loader {
        anchors.fill: cover
        active: card.canPlay && (hover.hovered || card.activeFocus)
        sourceComponent: Rectangle {
            radius: Metrics.radiusCard
            color: Theme.color.overlayScrim
            Rectangle {
                objectName: "collageCardPlay"
                anchors.left: parent.left; anchors.bottom: parent.bottom; anchors.margins: Metrics.overlayPad
                width: Metrics.overlayPlay; height: width
                radius: width / 2 // derived: a circle
                color: play.containsMouse ? Theme.color.accentHover : Theme.color.accent
                Icon { anchors.centerIn: parent; glyph: Icons.playerPlayFilled; filled: true; size: Metrics.iconNav; color: Theme.color.textOnAccent }
                MouseArea {
                    id: play
                    anchors.fill: parent; hoverEnabled: true; cursorShape: Qt.PointingHandCursor
                    onClicked: card.played()
                    onContainsMouseChanged: containsMouse ? TipState.show(I18n.tr("Play", I18n.rev), parent) : TipState.hide(parent)
                }
            }
        }
    }
    // What is read of Play, over the pointer or not. The card is the one stop
    // of Tab, and it draws nothing: the round one above does.
    Item {
        objectName: "collageCardPlayButton"
        visible: card.canPlay
        anchors.left: cover.left; anchors.bottom: cover.bottom; anchors.margins: Metrics.overlayPad
        width: Metrics.overlayPlay; height: width
        Accessible.role: Accessible.Button
        Accessible.name: I18n.tr("Play", I18n.rev) + ", " + card.name
        Accessible.onPressAction: card.played()
    }
    FocusRing { objectName: "collageCardRing"; control: cover; visible: card.activeFocus }

    Column {
        anchors.top: cover.bottom
        anchors.topMargin: Metrics.cardTextGap
        width: card.width
        Text {
            objectName: "collageCardName"
            width: parent.width
            text: card.name; textFormat: Text.PlainText; elide: Text.ElideRight
            font.pointSize: Type.body; font.weight: Type.medium
            color: Theme.color.textPrimary
        }
        Text {
            objectName: "collageCardDetail"
            width: parent.width
            text: card.detail; textFormat: Text.PlainText; elide: Text.ElideRight
            font.pointSize: Type.meta
            color: Theme.color.textSecondary
        }
    }
}
