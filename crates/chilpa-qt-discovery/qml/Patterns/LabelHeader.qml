import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.discovery
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"

// A label's page opens as an artist's: its logo, shown whole on a click,
// with its picture menu on a right click; the name; what the library holds
// of it; and, level with the logo's foot, the buttons the page puts there.
Item {
    id: header
    objectName: "labelHeader"
    property string name: ""
    // The label and the sources it is read from, as the page's records are.
    property string key: ""
    property bool activeImages: visible
    // Where the page puts its buttons.
    readonly property alias actions: buttons
    readonly property var held: JSON.parse(facts.document || "{}")
    readonly property int contentRev: Library.contentRev + Library.rev + Library.remoteRev
    function read() { if (visible && key !== "") facts.request("label", key, "", "{}", contentRev) }
    implicitHeight: Math.max(logo.height, buttons.y + buttons.height)
    // Once for all that changed together.
    onVisibleChanged: Qt.callLater(read)
    onKeyChanged: Qt.callLater(read)
    onContentRevChanged: Qt.callLater(read)
    Component.onCompleted: Qt.callLater(read)
    DiscoveryModel { id: facts; objectName: "labelFacts" }
    LabelLogo {
        id: logo
        objectName: "labelPageLogo"
        width: Math.min(Metrics.labelPageLogo, Math.round(header.width / 3)); height: implicitHeight // derived: room for the text on narrow windows
        radius: Metrics.radiusCard
        name: header.name
        activeImages: header.activeImages
        // The list asked for it; opening a page asks nobody.
        keptOnly: true
    }
    HoverHandler { parent: logo; cursorShape: logo.ready ? Qt.PointingHandCursor : Qt.ArrowCursor }
    TapHandler { parent: logo; onTapped: if (logo.ready) logoMenu.view(logo.source) }
    TapHandler {
        parent: logo
        acceptedButtons: Qt.RightButton
        onTapped: point => {
            const at = logo.mapToItem(header, point.position.x, point.position.y)
            logoMenu.popupAt(header.name, logo.ready ? logo.source : "", at.x, at.y, logo)
        }
    }
    EntityPictureMenu { id: logoMenu; anchors.fill: parent; label: true }
    Column {
        id: body
        anchors.left: logo.right; anchors.leftMargin: Metrics.blockGap; anchors.right: parent.right
        spacing: Metrics.gap8
        // The head of the page does not scroll: a company's whole legal name is cut.
        Text {
            objectName: "labelName"
            width: parent.width; text: header.name; textFormat: Text.PlainText
            wrapMode: Text.WrapAtWordBoundaryOrAnywhere; maximumLineCount: 3; elide: Text.ElideRight
            font.pointSize: Type.display; font.weight: Type.bold; color: Theme.color.textPrimary
        }
        // Its line is there before the counts are, so nothing moves.
        Text {
            objectName: "labelCounts"
            width: parent.width; textFormat: Text.PlainText; wrapMode: Text.Wrap
            text: header.held.albums === undefined ? "" : [I18n.trCount("{} album", "{} albums", header.held.albums, I18n.rev),
                I18n.trCount("{} track", "{} tracks", header.held.tracks, I18n.rev), header.held.tracks > 0 ? header.held.length : ""].filter(Boolean).join(" · ")
            font.pointSize: Type.meta; color: Theme.color.textSecondary
        }
    }
    Column {
        id: buttons
        anchors.left: body.left; anchors.right: body.right
        y: Math.max(body.height + Metrics.gap8, logo.height - height)
    }
}
