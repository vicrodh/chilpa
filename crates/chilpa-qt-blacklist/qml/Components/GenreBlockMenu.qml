import QtQuick
import app.chilpa.kit
import app.chilpa.blacklist
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// A genre's menu, from its page or its tile: Block this genre, or Show
// genre when it is hidden. A genre with subgenres asks first and names up
// to three of them, since they go with it. Opens where it is asked, in this
// item's coordinates; it holds nothing while closed. What the blacklist does
// not know as a genre opens nothing.
Item {
    id: host
    // The genre's route key, as Discovery navigates to it.
    property string genre: ""
    property var about: ({})
    readonly property var subgenres: about.subgenres || []
    readonly property string named: subgenres.length === 0 ? ""
        : (about.more || 0) > 0 ? I18n.trArgs("{} and {} more", [subgenres.join(", "), String(about.more)], I18n.rev)
        : subgenres.join(", ")

    function popupAt(genre, left, top) {
        host.genre = genre
        host.about = JSON.parse(Blacklist.genre(genre, Blacklist.rev) || "{}")
        if (host.about.blocked === undefined) return
        menu.active = true
        menu.item.entries = [{ text: host.about.blocked ? I18n.tr("Show genre", I18n.rev) : I18n.tr("Block this genre", I18n.rev),
            glyph: SourceGlyphs.blindEye, family: SourceGlyphs.font }]
        menu.item.x = left
        menu.item.y = top
        menu.item.open()
    }
    function choose() {
        if (host.about.blocked !== true && host.subgenres.length > 0) {
            confirm.active = true
            confirm.item.open()
            return
        }
        Blacklist.toggleGenre(host.genre)
    }

    Loader {
        id: menu
        objectName: "genreBlockMenu"
        active: false
        sourceComponent: Component { Menu {
            parent: host
            onChosen: Qt.callLater(host.choose)
        } }
    }
    Loader {
        id: confirm
        objectName: "genreBlockConfirmation"
        active: false
        sourceComponent: Component { ConfirmationDialog {
            title: I18n.trArgs("Block {}?", [host.about.name || ""], I18n.rev)
            message: I18n.trArgs("Its subgenres are hidden too: {}.", [host.named], I18n.rev)
            confirmText: I18n.tr("Block", I18n.rev)
            onConfirmed: Blacklist.toggleGenre(host.genre)
        } }
    }
}
