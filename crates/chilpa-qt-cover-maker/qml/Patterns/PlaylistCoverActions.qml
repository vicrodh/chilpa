import QtQuick
import app.chilpa.kit
import app.chilpa.cover.maker
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/artwork/qml/Components" as Artworks

// What a playlist's page offers over its cover: make one, choose a file, see
// it whole and save it. Nothing of it is built until it is asked for.
Item {
    id: root
    property int playlistId: 0
    property string name
    // The addresses the page shows; more than one is a mosaic.
    property var covers: []

    function popupAt(left, top) {
        const menu = place.need()
        menu.custom = CoverMaker.playlistChosen(playlistId, CoverMaker.rev)
        menu.showing = covers.length === 1
        menu.leads = [{ id: "make", glyph: Icons.layoutGrid, text: CoverMaker.editable("playlist", playlistId, CoverMaker.rev) ? I18n.tr("Edit cover…", I18n.rev) : I18n.tr("Create cover…", I18n.rev) }]
        menu.popupAt(left, top)
    }

    Deferred {
        id: place
        objectName: "playlistCoverMenu"
        sourceComponent: Artworks.CoverMenu {
            onExtra: CoverMaker.request("playlist", root.playlistId)
            onPictureAsked: CoverMaker.choosePlaylist(root.playlistId)
            onForget: CoverMaker.forgetPlaylist(root.playlistId)
            onView: lightbox.need().show(root.covers[0])
            onSave: CoverMaker.savePlaylist(root.playlistId, root.name)
        }
    }
    Deferred { id: lightbox; sourceComponent: Artworks.CoverLightbox {} }
}
