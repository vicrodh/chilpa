import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The whole form of a new playlist: the source it goes to, its fields, what
// went wrong and the buttons. The picker shows it when it creates, for new
// tracks or for the queue.
Flickable {
    id: pane
    property var sources: []
    property string sourceId: ""
    property string sourceName: ""
    property string notice: ""
    property alias form: form
    signal picked(string id, string name)
    signal created()
    signal cancelled()
    contentHeight: body.implicitHeight
    clip: true
    boundsBehavior: Flickable.StopAtBounds
    ScrollBar.vertical: ViewportScrollBar { gutter: -Metrics.gap8;}
    Column {
        id: body
        width: parent.width
        spacing: Metrics.gap12
        PlaylistSourceChooser { width: parent.width; sources: pane.sources; sourceId: pane.sourceId; sourceName: pane.sourceName; onPicked: (id, name) => pane.picked(id, name) }
        PlaylistForm { id: form; localMetadata: !pane.sourceId; offersFolder: !pane.sourceId; width: parent.width; onAccepted: pane.created() }
        PlaylistNotice { width: parent.width; text: pane.notice }
        Row {
            anchors.right: parent.right
            spacing: Metrics.gap8
            PillButton { text: I18n.tr("Cancel", I18n.rev); onClicked: pane.cancelled() }
            PillButton { objectName: "createPlaylist"; kind: "primary"; text: I18n.tr("Create playlist", I18n.rev); enabled: form.valid; onClicked: pane.created() }
        }
    }
}
