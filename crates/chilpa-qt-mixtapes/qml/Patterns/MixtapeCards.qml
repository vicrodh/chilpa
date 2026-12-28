import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// Collections, or the items of one, as cards. Tab reaches them as one stop,
// the arrows, Home and End go over them, and Enter opens. The card is the
// screen's, with a MixtapeCardOver on it: it says what each one is, and has
// the `entry` its signals carry.
GridView {
    id: cards
    property string label
    property bool selecting: false
    readonly property Flickable view: cards
    // By id, those chosen.
    property var picked: ({})
    signal opened(var entry, int index, int modifiers)
    signal played(var entry)
    signal menuAsked(var entry, Item card, real x, real y)

    leftMargin: Metrics.contentX
    rightMargin: Metrics.contentX
    bottomMargin: Metrics.contentBottom
    cellWidth: CardLayout.cardWidth + Metrics.gridGap
    cellHeight: CardLayout.cardHeight + Metrics.gridGap
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8; bottomClearance: Metrics.floatingPlayerClearance }

    Accessible.role: Accessible.List
    Accessible.name: label
    activeFocusOnTab: count > 0
    keyNavigationEnabled: true
    onCurrentIndexChanged: if (activeFocus) positionViewAtIndex(currentIndex, GridView.Contain)
    onActiveFocusChanged: if (activeFocus && currentItem && currentItem.activeFocus) positionViewAtIndex(currentIndex, GridView.Contain)
    Keys.onPressed: event => {
        const card = currentItem
        if (event.key === Qt.Key_Home) currentIndex = 0
        else if (event.key === Qt.Key_End) currentIndex = count - 1
        else if (!card) return
        else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || selecting && event.key === Qt.Key_Space) { if (!event.isAutoRepeat) opened(card.entry, currentIndex, event.modifiers) }
        else if (event.key === Qt.Key_Menu) menuAsked(card.entry, card, card.width / 2, card.width / 2) // derived: from the middle of its cover
        else return
        event.accepted = true
    }
}
