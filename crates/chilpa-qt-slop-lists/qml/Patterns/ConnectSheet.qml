import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// Before the first request: a model to connect, with the listener's own
// key, in the plugin's settings. Beside it, what leaves this computer and
// who pays for it, said before anything is sent.
Flow {
    id: sheet
    // The plugin's options: {windows_local_blocked}.
    property var options: ({})
    readonly property var providers: ["Anthropic", "OpenAI", "Google Gemini", "xAI", "Moonshot AI", "DeepSeek", "Mistral AI", "OpenRouter", "Ollama", "LM Studio"]

    spacing: Metrics.gap16

    Column {
        width: Math.min(sheet.width, SlopTheme.column - SlopTheme.side)
        spacing: Metrics.gap12
        Text { text: I18n.tr("Connect a model", I18n.rev); color: Theme.color.textPrimary; font.pixelSize: Type.section; font.weight: Type.heading }
        Text {
            width: parent.width
            wrapMode: Text.WordWrap
            text: I18n.tr("AI Lists asks a model you choose, with your own key, or one that runs on this computer. Choose the provider, paste the key and pick the model in the plugin's settings.", I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        Flow {
            width: parent.width
            spacing: Metrics.gap6
            Repeater { model: sheet.providers; delegate: Chip { required property string modelData; text: modelData; onClicked: Navigation.goKey("settings", "plugins") } }
        }
        Text {
            visible: sheet.options.windows_local_blocked === true
            width: parent.width
            wrapMode: Text.WordWrap
            text: I18n.tr("On Windows the plugin's sandbox cannot reach a model on this computer: choose a provider with a key.", I18n.rev)
            color: Theme.color.statusWarning
            font.pixelSize: Type.small
        }
        PillButton {
            objectName: "slopOpenSettings"
            kind: "primary"
            glyph: Icons.settings
            text: I18n.tr("Open AI Lists settings", I18n.rev)
            onClicked: Navigation.goKey("settings", "plugins")
        }
        Text {
            width: parent.width
            wrapMode: Text.WordWrap
            text: I18n.tr("In Settings › Plugins, open AI Lists. The key is saved in the plugin's own folder on this computer; removing the plugin removes it.", I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
        }
    }

    Column {
        width: Math.min(sheet.width, SlopTheme.side)
        spacing: Metrics.gap12
        Repeater {
            model: [
                { title: I18n.tr("What leaves this computer", I18n.rev), text: I18n.tr("Your request. To fill gaps in your library, the tracks that fit it: title, artist, album, year and genre, compressed. Never file paths, accounts, plays, ratings or tags.", I18n.rev) },
                { title: I18n.tr("Who pays", I18n.rev), text: I18n.tr("Each request is billed to your account by the provider. AI Lists shows the tokens of every run. A local model costs nothing.", I18n.rev) }
            ]
            delegate: Rectangle {
                required property var modelData
                width: parent.width
                height: note.implicitHeight + Metrics.gap12 * 2 // derived: padding above and below
                radius: Metrics.radiusCard
                color: Theme.color.surfacePanel
                border.color: Theme.color.strokeHairline
                Column {
                    id: note
                    anchors { left: parent.left; right: parent.right; top: parent.top; margins: Metrics.gap12 }
                    spacing: Metrics.gap4
                    Text { text: modelData.title; color: Theme.color.textPrimary; font.pixelSize: Type.row; font.weight: Type.semibold }
                    Text { width: parent.width; wrapMode: Text.WordWrap; text: modelData.text; color: Theme.color.textSecondary; font.pixelSize: Type.small }
                }
            }
        }
    }
}
