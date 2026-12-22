import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Vertical A-Z jump rail beside a sidebar entity list; unavailable letters stay dimmed.
Column {
    id: rail
    // Pairs of [rowIndex, letter] produced by the backend's alphabetical grouping.
    property var letters: []
    signal jumped(int rowIndex, string letter)
    readonly property var indexByLetter: {
        const map = ({})
        const items = Array.isArray(letters) ? letters : []
        for (let i = 0; i < items.length; ++i) {
            const pair = items[i]
            if (Array.isArray(pair) && pair.length >= 2 && map[pair[1]] === undefined) map[pair[1]] = pair[0]
        }
        return map
    }
    width: Metrics.scenePadLeft
    Repeater {
        model: ["#","A","B","C","D","E","F","G","H","I","J","K","L","M","N","O","P","Q","R","S","T","U","V","W","X","Y","Z"]
        Text {
            id: keyLabel
            required property string modelData
            readonly property bool available: rail.indexByLetter[modelData] !== undefined
            width: rail.width
            height: Metrics.sceneRailCell
            horizontalAlignment: Text.AlignHCenter
            verticalAlignment: Text.AlignVCenter
            text: modelData
            font.pointSize: Type.micro
            color: available ? (hover.hovered ? Theme.color.accentHover : Theme.color.accent) : Theme.color.textTertiary
            opacity: available ? 1 : Metrics.disabledOpacity
            HoverHandler { id: hover; cursorShape: keyLabel.available ? Qt.PointingHandCursor : Qt.ArrowCursor }
            TapHandler { enabled: keyLabel.available; onTapped: rail.jumped(rail.indexByLetter[keyLabel.modelData], keyLabel.modelData) }
        }
    }
}
