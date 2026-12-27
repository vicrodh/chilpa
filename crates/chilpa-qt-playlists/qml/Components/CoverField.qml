import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.cover.maker
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A playlist's cover in its form: the picture, and what can be done with it.
// One that is there already changes at once; for one still to be made
// (`playlistId` 0), `picked` is the image it will take.
Row {
    id: root
    property int playlistId: 0
    property string picked
    signal makeAsked()
    signal chooseAsked()
    signal forgotten()
    readonly property int rev: CoverMaker.rev + Playlists.rev
    readonly property bool kept: playlistId !== 0
    readonly property bool chosen: kept ? CoverMaker.playlistChosen(playlistId, rev) : picked !== ""
    readonly property string shown: kept ? String(Playlists.covers(playlistId, rev)[0] || "") : ""
    spacing: Metrics.gap12

    ArtTile {
        objectName: "coverFieldPicture"
        width: Metrics.playlistPickerRow
        height: width
        radius: Metrics.radiusArtSmall
        source: root.kept ? root.shown : LocalPaths.toUrl(root.picked)
        fallbackGlyph: Icons.photo
    }
    Flow {
        width: root.width - Metrics.playlistPickerRow - root.spacing
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap8
        PillButton { objectName: "coverFieldMake"; visible: root.kept; text: CoverMaker.editable("playlist", root.playlistId, root.rev) ? I18n.tr("Edit cover", I18n.rev) : I18n.tr("Create cover", I18n.rev); onClicked: root.makeAsked() }
        PillButton { objectName: "coverFieldChoose"; text: I18n.tr("Choose file", I18n.rev); onClicked: root.kept ? CoverMaker.choosePlaylist(root.playlistId) : root.chooseAsked() }
        PillButton { objectName: "coverFieldForget"; visible: root.chosen; kind: "ghost"; text: I18n.tr("Remove", I18n.rev); onClicked: root.kept ? CoverMaker.forgetPlaylist(root.playlistId) : root.forgotten() }
    }
}
