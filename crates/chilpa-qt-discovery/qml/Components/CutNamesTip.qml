import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Hangs from a line of joined names. When the line is cut short, hovering it
// for a moment or clicking it opens the whole list, each name a button.
Item {
    id: root
    // The line this one speaks for; its truncated flag says when it is cut.
    property Text line: parent
    property var names: []
    readonly property bool cut: !!line && line.truncated && names.length > 1
    readonly property alias opened: popup.opened
    signal chosen(string name)
    width: 0; height: 0

    function show() { if (cut && !popup.opened) popup.open() }
    // A MouseArea, not a handler: it takes the press, so the row under the
    // line does not open too, and it lets go of it while the line is whole.
    MouseArea {
        parent: root.line
        anchors.fill: parent
        enabled: root.cut
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onContainsMouseChanged: if (containsMouse) rest.restart(); else rest.stop()
        onClicked: root.show()
    }
    Timer { id: rest; interval: Metrics.tooltipDelay; onTriggered: root.show() }
    NameListTip {
        id: popup
        objectName: "cutNamesTip"
        names: root.names
        anchor: root.line
        title: I18n.tr("Performers", I18n.rev)
        onChosen: name => root.chosen(name)
    }
}
