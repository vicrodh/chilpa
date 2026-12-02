import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The line under the player's views: Back out of a place, then what is
// listed and its size, how many albums have no cover on the player, and
// whether the player holds more files than Chilpa lists at once.
Flow {
    id: line
    property var device: ({})
    // What is listed, counted by kind ("12 albums").
    property string noun
    property bool busy: false
    signal backAsked()
    spacing: Metrics.gap14

    BarIconButton { objectName: "devicePlayerBack"; visible: line.device.can_back === true; glyph: Icons.chevronLeft; tip: I18n.tr("Back", I18n.rev); enabled: !line.busy; onClicked: line.backAsked() }
    Repeater {
        model: [
            { name: "devicePlayerCount", shown: true, text: [line.device.location, line.noun, line.device.bytes_text].filter(Boolean).join(" · ") },
            { name: "devicePlayerNoCover", shown: (line.device.no_cover || 0) > 0, text: I18n.trCount("{} album has no cover on the player", "{} albums have no cover on the player", Math.max(0, line.device.no_cover || 0), I18n.rev) },
            { name: "devicePlayerIncomplete", shown: line.device.complete === false, text: I18n.tr("The player holds more files than Chilpa lists at once.", I18n.rev) }
        ]
        Text {
            required property var modelData
            objectName: modelData.name
            visible: modelData.shown
            width: Math.min(implicitWidth, line.width)
            height: Metrics.button28
            verticalAlignment: Text.AlignVCenter
            text: modelData.text
            textFormat: Text.PlainText
            elide: Text.ElideMiddle
            font.capitalization: Font.AllUppercase
            font.pointSize: Type.label
            font.weight: Type.semibold
            font.letterSpacing: Type.labelTracking
            color: Theme.color.textSecondary
        }
    }
}
