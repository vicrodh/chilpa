import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as Confirmations
import QtQuick.Effects
import app.chilpa
import app.chilpa.playlists
import app.chilpa.mixtapes
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// Bulk actions for the opt-in selection mode on a playlist.
Item {
    id: bar

    property TrackListModel model
    property string playlistName
    property bool canRemove: true
    signal finished()

    implicitWidth: actions.implicitWidth + Metrics.selectionHorizontalPadding
    implicitHeight: Metrics.selectionBarHeight

    Shadow {
        anchors.fill: panel
        radius: panel.radius
        offset.y: Metrics.shadowElevatedY
        blur: Metrics.shadowElevatedBlur
        color: Theme.color.shadowElevated
    }
    Rectangle {
        id: panel
        anchors.fill: parent
        radius: Metrics.radiusPanel
        color: Theme.color.surfaceRaised
        Edge {}
    }
    Row {
        id: actions
        anchors.centerIn: parent
        spacing: Metrics.gap6

        Text {
            anchors.verticalCenter: parent.verticalCenter
            rightPadding: Metrics.gap10
            text: I18n.trCount("{} track", "{} tracks", bar.model.selectedCount, I18n.rev)
            font.pointSize: Type.body
            font.weight: Type.semibold
            color: Theme.color.textPrimary
        }
        IconButton {
            glyph: Icons.heart
            tip: I18n.tr("Add to favorites", I18n.rev)
            onClicked: bar.model.favoriteChosen(bar.model.selectedAnyRow(), true)
        }
        IconButton {
            glyph: Lucide.listEnd
            iconFamily: Lucide.font
            tip: I18n.tr("Add to queue", I18n.rev)
            onClicked: bar.model.queue(bar.model.selectedAnyRow())
        }
        IconButton {
            glyph: Lucide.listStart
            iconFamily: Lucide.font
            tip: I18n.tr("Play next", I18n.rev)
            onClicked: bar.model.playNext(bar.model.selectedAnyRow())
        }
        IconButton {
            glyph: Lucide.listPlus
            iconFamily: Lucide.font
            tip: I18n.tr("Play later", I18n.rev)
            onClicked: bar.model.playLater(bar.model.selectedAnyRow(), bar.playlistName)
        }
        IconButton {
            id: add
            glyph: Icons.playlistAdd
            tip: I18n.tr("Add to playlist…", I18n.rev)
            onClicked: AddToPlaylist.show(bar.model.selectedTrackIdsJson())
        }
        IconButton {
            objectName: "playlistSelectionCollect"
            visible: Prefs.collectionsOn
            glyph: Icons.stack2
            tip: I18n.tr("Add to collection…", I18n.rev)
            onClicked: Mixtapes.ask("tracks", bar.model.selectedTrackIdsJson())
        }
        IconButton {
            visible: bar.canRemove
            glyph: Icons.trash
            tip: I18n.tr("Remove from playlist", I18n.rev)
            onClicked: removal.show(bar.model,bar.model.selectedAnyRow())
        }
        Rectangle {
            anchors.verticalCenter: parent.verticalCenter
            width: 1
            height: Metrics.iconNav
            color: Theme.color.strokeHairline
        }
        IconButton {
            glyph: Icons.x
            tip: I18n.tr("Finish selecting", I18n.rev)
            onClicked: bar.finished()
        }
    }
    Confirmations.ModelActionConfirmation { id: removal }
}
