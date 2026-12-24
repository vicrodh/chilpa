import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.artwork
import "qrc:/qt/qml/app/chilpa/artwork/qml/Components"

// A composer's picture menu, as an artist's: add, change or remove the
// picture the listener chose, view it whole and save it. A composer and an
// artist of the same name share the one picture chosen for that name.
Item {
    id: host
    property string name: ""
    property url picture
    // The portrait the menu was opened on, which looks for its picture.
    property var portrait: null
    function view(picture) { lightbox.active = true; lightbox.item.show(picture) }
    // Opens at `x`, `y` of this item, with the rows of now.
    function popupAt(name, picture, x, y, portrait) {
        host.name = name; host.picture = picture; host.portrait = portrait || null
        menu.active = true
        menu.item.custom = Artwork.artist(name, Artwork.rev).toString() !== ""
        menu.item.showing = picture.toString() !== ""
        menu.item.findable = host.portrait?.findable === true
        menu.item.popupAt(x, y)
    }
    Loader {
        id: menu
        active: false
        sourceComponent: Component { CoverMenu {
            objectName: "composerPictureMenu"
            parent: host
            kind: "artist"
            onPictureAsked: Artwork.chooseArtist(host.name)
            // A recycled card may show somebody else by now.
            onFind: if (host.portrait?.name === host.name) host.portrait.look()
            onForget: Artwork.forgetArtist(host.name)
            onView: host.view(host.picture)
            onSave: Artwork.saveArtist(host.name, host.picture)
        } }
    }
    Loader { id: lightbox; active: false; sourceComponent: Component { CoverLightbox {} } }
}
