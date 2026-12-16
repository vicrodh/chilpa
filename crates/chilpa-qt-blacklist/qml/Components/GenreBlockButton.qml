import QtQuick
import app.chilpa.kit
import app.chilpa.blacklist
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A genre page's "More", round like the one on an artist's page, with the
// genre's menu under it. Only for what the blacklist knows as a genre.
Item {
    id: block
    // The genre's route key, as Discovery navigates to it.
    property string genre: ""
    // Drawn without asking the list, and inert, for the Gallery.
    property bool preview: false
    visible: preview || genre !== "" && JSON.parse(Blacklist.genre(genre, Blacklist.rev) || "{}").blocked !== undefined
    implicitWidth: more.width
    implicitHeight: more.height

    IconButton {
        id: more
        objectName: "genreMoreAction"
        round: true
        size: Metrics.button32
        glyph: Icons.dots
        tip: I18n.tr("More", I18n.rev)
        onClicked: if (!block.preview) menu.popupAt(block.genre, 0, more.height + Metrics.gap4)
    }
    GenreBlockMenu {
        id: menu
        anchors.fill: parent
    }
}
