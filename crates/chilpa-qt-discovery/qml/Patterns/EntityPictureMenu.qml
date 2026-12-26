import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.artwork
import "qrc:/qt/qml/app/chilpa/artwork/qml/Components"

// A composer's or a label's picture menu, as an artist's: look for a
// picture, add, change or remove it, view it whole and save it. A composer
// and an artist of the same name share the one picture chosen for that name;
// a label's logo is kept apart.
Item {
    id: host
    // The pictures are the logos of record labels.
    property bool label: false
    property string name: ""
    property url picture
    // The portrait the menu was opened on, which looks for its picture.
    property var portrait: null
    function view(picture) { lightbox.active = true; lightbox.item.show(picture) }
    // Opens at `x`, `y` of this item, with the rows of now.
    function popupAt(name, picture, x, y, portrait) {
        host.name = name; host.picture = picture; host.portrait = portrait || null
        menu.active = true
        // A logo found by itself can be taken away too: it stays away.
        menu.item.custom = host.label ? picture.toString() !== "" || Artwork.label(name, Artwork.rev).toString() !== ""
            : Artwork.artist(name, Artwork.rev).toString() !== ""
        menu.item.showing = picture.toString() !== ""
        menu.item.findable = host.portrait?.findable === true
        menu.item.popupAt(x, y)
    }
    Loader {
        id: menu
        active: false
        sourceComponent: Component { CoverMenu {
            objectName: host.label ? "labelLogoMenu" : "composerPictureMenu"
            parent: host
            kind: "artist"
            onPictureAsked: host.label ? Artwork.chooseLabel(host.name) : Artwork.chooseArtist(host.name)
            // A recycled card may show somebody else by now.
            onFind: {
                if (host.portrait?.name !== host.name) return
                if (host.label) Artwork.lookForLabel(host.name)
                host.portrait.look()
            }
            onForget: host.label ? Artwork.removeLabel(host.name) : Artwork.forgetArtist(host.name)
            onView: host.view(host.picture)
            onSave: Artwork.saveArtist(host.name, host.picture)
        } }
    }
    Loader { id: lightbox; active: false; sourceComponent: Component { CoverLightbox {} } }
}
