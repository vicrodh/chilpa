import QtQuick
import app.chilpa.kit
import "../Theme"
import "../Primitives"

ArtTile {
    id: portrait
    property string name: ""
    property string mbid: ""
    property url chosen
    // The name is a record label's, and the picture its logo.
    property bool label: false
    // Only a picture found before is shown; the web waits until it is asked for.
    property bool keptOnly: false
    // The listener took the picture away: none is shown until they ask for one.
    property bool removed: false
    property bool activeImages: visible
    readonly property string credit: photo.credit
    readonly property string creditPage: photo.page
    // Without a picture, and with nobody's to show in its place: it can be
    // looked for now.
    readonly property bool findable: activeImages && chosen.toString() === "" && !ready && photo.search !== "looking"
    function look() { photo.look() }
    source: activeImages ? chosen.toString() !== "" ? chosen : photo.source : ""
    Accessible.description: credit
    PortraitModel {
        id: photo
        objectName: "portraitResolver"
        name: portrait.name; mbid: portrait.mbid
        label: portrait.label; keptOnly: portrait.keptOnly
        active: portrait.activeImages && portrait.chosen.toString() === "" && !portrait.removed
    }
    HoverHandler {
        onHoveredChanged: hovered && portrait.credit !== "" ? TipState.show(portrait.credit + "\n" + portrait.creditPage, portrait) : TipState.hide(portrait)
    }
    // How a search the listener asked for goes, over the empty picture; its
    // end stays long enough to read.
    Loader {
        anchors.fill: parent
        z: 1
        active: photo.search !== ""
        sourceComponent: Component { Rectangle {
            radius: portrait.radius
            color: Theme.color.surfacePanel
            Edge { radius: parent.radius }
            Text {
                objectName: "portraitSearch"
                anchors.fill: parent; anchors.margins: parent.width / 7 // derived: inside the circle
                horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
                wrapMode: Text.Wrap; elide: Text.ElideRight; textFormat: Text.PlainText
                font.pointSize: Type.meta; color: Theme.color.textSecondary
                text: photo.search === "looking" ? I18n.tr("Looking for an image…", I18n.rev)
                    : photo.search === "missing" ? I18n.tr("No image found", I18n.rev)
                    : photo.search === "off" ? I18n.tr("MusicBrainz is off in Settings", I18n.rev)
                    : I18n.tr("No answer. Try again later.", I18n.rev)
            }
            Timer { objectName: "portraitSearchEnd"; interval: 6000; running: photo.search !== "" && photo.search !== "looking"; onTriggered: photo.settle() }
        } }
    }
    onActiveImagesChanged: if (!activeImages) TipState.hide(portrait)
    Component.onDestruction: TipState.hide(portrait)
}
