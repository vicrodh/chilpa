import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// How Moods goes, in a line or two under the title, and what can be done
// about it. Its place stays once it had one: what is under it does not move
// when it has less to say, or nothing.
Item {
    id: line
    property var said: ({})
    property bool working: false
    // Going on is what the page is for: stopping is never its main button.
    property bool primary: false
    signal pressed(string act)

    readonly property bool shows: (said.title || "") !== ""
    readonly property var buttons: said.buttons || []
    readonly property bool shared: said.share !== undefined && said.share !== null
    readonly property bool beside: width >= Metrics.confirmWidth + actions.wide
    property real peak: 0
    readonly property real wanted: shows ? words.y + words.height + (beside ? 0 : actions.height > 0 ? actions.height + Metrics.gap12 : 0) : 0
    onWantedChanged: peak = Math.max(peak, wanted)
    onWidthChanged: peak = wanted
    implicitHeight: Math.max(peak, wanted)

    Column {
        id: words
        width: line.beside && actions.wide > 0 ? line.width - actions.wide - Metrics.gap24 : line.width
        spacing: Metrics.gap4
        visible: line.shows
        Text {
            objectName: "moodsLineTitle"
            width: parent.width
            text: line.said.title || ""
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            font.pointSize: Type.body
            font.weight: Type.medium
            color: line.said.failed ? Theme.color.statusNegative : Theme.color.textPrimary
            Accessible.role: Accessible.StaticText
            Accessible.name: text
        }
        Text {
            objectName: "moodsLineDetail"
            width: parent.width
            visible: text !== ""
            text: line.said.detail || ""
            textFormat: Text.PlainText
            wrapMode: Text.Wrap
            font.pointSize: Type.meta
            color: Theme.color.textSecondary
        }
        StatusArea {
            objectName: "moodsLineBar"
            width: parent.width
            visible: line.working || line.shared
            lines: 0
            progress: line.shared ? line.said.share : -1
            indeterminate: line.working && !line.shared
        }
    }
    Flow {
        id: actions
        readonly property real wide: natural.width
        visible: line.shows
        x: line.beside ? line.width - width : 0
        y: line.beside ? 0 : words.height + Metrics.gap12
        width: Math.min(line.width, wide)
        spacing: Metrics.gap8
        Repeater {
            model: line.buttons.length
            PillButton {
                required property int index
                readonly property var button: line.buttons[index] || ({})
                objectName: "moodsAct-" + button.act
                maximumWidth: line.width
                kind: line.primary && index === 0 && ["ask", "resume"].includes(button.act) ? "primary" : "secondary"
                text: button.text || ""
                onClicked: line.pressed(button.act)
            }
        }
    }
    // The buttons on one line, to know whether they fit beside the words.
    Row {
        id: natural
        visible: false
        spacing: Metrics.gap8
        Repeater { model: line.buttons; PillButton { required property var modelData; text: modelData.text } }
    }
}
