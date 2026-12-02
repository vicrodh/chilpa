import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Words in capitals that choose what a list shows, the way the design names
// its views (ALBUMS ARTISTS SONGS). `options` is a list of { value, text }. The chosen
// word is in the primary ink; `small` is the origin filter's size, whose
// chosen word takes the accent. The words wrap when the row is narrow, and
// Left and Right move the choice.
Item {
    id: tabs
    property var options: []
    property string current
    property bool small: false
    property string prefix: "deviceTab"
    signal activated(string value)
    // The width the words ask for on one line.
    readonly property real natural: Array.from(flow.children).reduce((sum, item) => sum + (item.objectName !== "" ? item.implicitWidth : 0), 0)
        + flow.spacing * Math.max(0, options.length - 1)
    implicitWidth: natural
    implicitHeight: flow.height
    activeFocusOnTab: enabled
    Accessible.role: Accessible.PageTabList
    Keys.onPressed: (event) => {
        const step = event.key === Qt.Key_Left ? -1 : event.key === Qt.Key_Right ? 1 : 0
        const next = tabs.options.findIndex(option => option.value === tabs.current) + step
        if (step === 0 || event.isAutoRepeat || next < 0 || next >= tabs.options.length) return
        tabs.activated(tabs.options[next].value)
        event.accepted = true
    }

    Flow {
        id: flow
        width: tabs.width
        spacing: tabs.small ? Metrics.gap12 : Metrics.gap16
        Repeater {
            model: tabs.options
            Text {
                id: word
                required property var modelData
                readonly property bool chosen: modelData.value === tabs.current
                objectName: tabs.prefix + "_" + modelData.value
                text: modelData.text
                textFormat: Text.PlainText
                font.capitalization: Font.AllUppercase
                font.pointSize: tabs.small ? Type.label : Type.body
                font.weight: tabs.small ? Type.semibold : Type.medium
                font.letterSpacing: Type.labelTracking
                color: !chosen ? Theme.color.textSecondary : tabs.small ? Theme.color.accent : Theme.color.textPrimary
                opacity: tabs.enabled ? 1 : Metrics.disabledOpacity
                Accessible.role: Accessible.PageTab
                Accessible.name: modelData.text
                Accessible.selected: chosen
                Accessible.onPressAction: if (tabs.enabled && !chosen) tabs.activated(modelData.value)
                MouseArea {
                    anchors.fill: parent
                    enabled: tabs.enabled
                    cursorShape: Qt.PointingHandCursor
                    onClicked: if (!word.chosen) tabs.activated(word.modelData.value)
                }
            }
        }
    }
    FocusRing { control: tabs }
}
