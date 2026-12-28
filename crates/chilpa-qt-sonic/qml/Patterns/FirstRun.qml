import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What Moods is, for whoever has not turned it on.
Column {
    id: first
    property int played: 0
    property string action
    signal pressed()
    spacing: Metrics.gap16

    Text {
        width: parent.width
        text: I18n.tr("Play your library by how it sounds", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.titleSmall
        font.weight: Type.bold
        color: Theme.color.textPrimary
    }
    Text {
        objectName: "firstRunText"
        width: Math.min(parent.width, Metrics.playlistModalWidth + Metrics.confirmWidth)
        text: first.played > 0 ? I18n.trArgs("Chilpa listens to your files and groups them by feel. It starts with the {} tracks you've played, so the first mixes are ready in minutes. The rest joins while you keep listening.", [String(first.played)], I18n.rev)
            : I18n.tr("Chilpa listens to your files and groups them by feel. The first mixes are ready in minutes.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
    PillButton { objectName: "moodsTurnOn"; maximumWidth: first.width; kind: "primary"; text: first.action; onClicked: first.pressed() }
    Text {
        width: parent.width
        text: I18n.tr("It is one download, and you see its size first. Your music never leaves this computer.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.meta
        color: Theme.color.textTertiary
    }
}
