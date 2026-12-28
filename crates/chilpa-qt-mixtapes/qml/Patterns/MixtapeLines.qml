import QtQuick
import QtQuick.Controls.Basic
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// Collections as lines, with the keys their cards have (MixtapeCards): Tab
// reaches them as one stop, the arrows, Home and End go over them, and Enter
// opens.
ListView {
    id: lines
    property string label
    signal opened(var entry)
    signal played(var entry)
    signal menuAsked(var entry, Item line, real x, real y)

    leftMargin: Metrics.contentX
    rightMargin: Metrics.contentX
    bottomMargin: Metrics.contentBottom
    spacing: Metrics.gap2
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8; bottomClearance: Metrics.floatingPlayerClearance }

    Accessible.role: Accessible.List
    Accessible.name: label
    activeFocusOnTab: count > 0
    keyNavigationEnabled: true
    onCurrentIndexChanged: if (activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
    onActiveFocusChanged: if (activeFocus && currentItem && currentItem.activeFocus) positionViewAtIndex(currentIndex, ListView.Contain)
    Keys.onPressed: event => {
        const line = currentItem
        if (event.key === Qt.Key_Home) currentIndex = 0
        else if (event.key === Qt.Key_End) currentIndex = count - 1
        else if (!line) return
        else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter || event.key === Qt.Key_Space) { if (!event.isAutoRepeat) opened(line.entry) }
        else if (event.key === Qt.Key_Menu) menuAsked(line.entry, line, line.width / 2, line.height / 2) // derived: from its middle
        else return
        event.accepted = true
    }

    delegate: MixtapeLine {
        id: line
        required property var entry
        required property int index
        width: ListView.view.width - Metrics.contentHorizontalMargins
        rowIndex: index
        mixtape: entry
        onOpened: { lines.currentIndex = index; lines.opened(entry) }
        onPlayed: lines.played(entry)
        onMenuAsked: (x, y) => lines.menuAsked(entry, line, x, y)
    }
}
