import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The player, the memory card or the folder, drawn generic in the theme's
// colors, or the picture the person chose for this profile. The picture
// changes only from the context menu (right click, press and hold, the Menu
// key or Shift+F10), which a small button over the drawing also opens while
// the pointer is on it or the art has the keyboard; there is no button
// otherwise. The picture is drawn as it is, with its transparency.
// `kind` is the facade's: "player", "card" or "folder".
Item {
    id: art
    property string kind: "player"
    property string picture
    property bool dim: false
    property bool editable: false
    readonly property string asker: "devicePicture"
    // A drawing that stops being editable closes a menu left open.
    onEditableChanged: if (!editable) menu.close()
    signal pictureChosen(string path)
    signal genericAsked()
    function openMenu(left, top) {
        if (!editable) return
        menu.x = left
        menu.y = top
        menu.open()
    }
    // The menu at the middle of the art, for the keyboard and screen readers.
    function openAtCenter() { openMenu(width / 2, height / 2) }
    implicitWidth: DeviceLayout.artWidth
    implicitHeight: DeviceLayout.artHeight
    width: implicitWidth
    height: implicitHeight
    opacity: dim ? Metrics.disabledOpacity : 1
    activeFocusOnTab: editable
    Accessible.role: Accessible.Graphic
    Accessible.focusable: editable
    Accessible.onPressAction: art.openAtCenter()
    Keys.onMenuPressed: art.openAtCenter()
    Keys.onPressed: event => {
        if (event.key === Qt.Key_F10 && (event.modifiers & Qt.ShiftModifier)) {
            art.openAtCenter()
            event.accepted = true
        }
    }
    Accessible.name: ({ player: I18n.tr("Player", I18n.rev), card: I18n.tr("Memory card", I18n.rev), folder: I18n.tr("Folder", I18n.rev) })[kind] || ""

    // A piece of a drawing, placed by fractions of the drawing's frame.
    component Part: Rectangle {
        property real across
        property real down
        property real wide
        property real tall
        x: parent.width * across
        y: parent.height * down
        width: parent.width * wide
        height: parent.height * tall
    }

    Item {
        objectName: "deviceArtPlayer"
        visible: art.picture === "" && art.kind !== "card" && art.kind !== "folder"
        anchors.centerIn: parent
        width: art.width * 0.8 // derived: the drawing's 96 of 120 units
        height: art.height * 0.95 // derived: its 160 of 168 units
        Part { across: 0.04; down: 0.0125; wide: 0.92; tall: 0.975; radius: Metrics.radiusCard; color: Theme.color.surfacePanel; border.width: Metrics.cardRing; border.color: Theme.color.textSecondary }
        Part { across: 0.125; down: 0.075; wide: 0.75; tall: 0.525; radius: Metrics.radiusArtSmall; color: Theme.color.fillField }
        Part { across: 0.23; down: 0.1625; wide: 0.3125; tall: 0.1875; radius: Metrics.hairline; color: Theme.color.accent }
        Part { across: 0.23; down: 0.4; wide: 0.48; tall: 0.025; radius: Metrics.hairline; color: Theme.color.textTertiary }
        Part { across: 0.23; down: 0.4625; wide: 0.3125; tall: 0.025; radius: Metrics.hairline; color: Theme.color.textTertiary }
        Part {
            across: 0.3125; down: 0.675; wide: 0.375; tall: 0.225
            radius: width / 2 // derived: the wheel is round
            color: "transparent"
            border.width: Metrics.cardRing
            border.color: Theme.color.textSecondary
        }
        Part {
            across: 0.4375; down: 0.75; wide: 0.125; tall: 0.075
            radius: width / 2 // derived: the wheel's round center
            color: Theme.color.textTertiary
        }
        Part { across: 0.96; down: 0.2125; wide: 0.04; tall: 0.1375; radius: Metrics.hairline; color: Theme.color.textSecondary }
    }
    Item {
        objectName: "deviceArtCard"
        visible: art.picture === "" && art.kind === "card"
        anchors.centerIn: parent
        width: art.width * 0.7 // derived: the card's 84 of 120 units
        height: art.height * 0.667 // derived: its 112 of 168 units
        Part {
            across: 0.024; down: 0.018; wide: 0.952; tall: 0.964
            radius: Metrics.radiusArtSmall
            topRightRadius: width * 0.3 // derived: the card's cut corner, rounded
            color: Theme.color.surfacePanel
            border.width: Metrics.cardRing
            border.color: Theme.color.textSecondary
        }
        Repeater {
            model: 4 // derived: a card's four contacts
            Part {
                required property int index
                across: 0.167 + index * 0.119 // derived: the first contact's left edge plus 0.119 of the card's width per contact
                down: 0.071; wide: 0.06; tall: 0.143; radius: Metrics.hairline; color: Theme.color.textTertiary }
        }
        Part { across: 0.19; down: 0.5; wide: 0.62; tall: 0.27; radius: Metrics.radiusArtSmall; color: Theme.color.accent }
    }
    Item {
        objectName: "deviceArtFolder"
        visible: art.picture === "" && art.kind === "folder"
        anchors.centerIn: parent
        width: art.width * 0.933 // derived: the folder's 112 of 120 units
        height: art.height * 0.536 // derived: its 90 of 168 units
        Part { across: 0.036; down: 0.089; wide: 0.41; tall: 0.2; radius: Metrics.radiusArtSmall; color: Theme.color.surfacePanel; border.width: Metrics.cardRing; border.color: Theme.color.textSecondary }
        Part { across: 0.036; down: 0.2; wide: 0.929; tall: 0.756; radius: Metrics.radiusArtSmall; color: Theme.color.surfacePanel; border.width: Metrics.cardRing; border.color: Theme.color.textSecondary }
        Part { across: 0.357; down: 0.444; wide: 0.286; tall: 0.289; radius: Metrics.radiusArtSmall; color: Theme.color.accent }
    }
    // The frame the picture is drawn in: the whole art for a drawing, the
    // square the picture takes when there is one.
    Item {
        id: frame
        anchors.centerIn: parent
        width: art.width
        height: art.picture !== "" ? art.width : art.height
    }
    Image {
        objectName: "deviceArtPicture"
        visible: art.picture !== ""
        anchors.fill: frame
        fillMode: Image.PreserveAspectFit
        asynchronous: true
        cache: false // the address carries the picture's version, and a new picture must show
        sourceSize.width: DeviceLayout.artWidth * Screen.devicePixelRatio // derived: the art's own width in device pixels
        sourceSize.height: DeviceLayout.artWidth * Screen.devicePixelRatio // derived: the frame is square
        source: art.picture
        Accessible.ignored: true
    }

    HoverHandler { id: hover }
    TapHandler { acceptedButtons: Qt.RightButton; onTapped: point => art.openMenu(point.position.x, point.position.y) }
    // no cursor: a long press is for touch, which has no pointer
    TapHandler { acceptedButtons: Qt.LeftButton; onLongPressed: art.openAtCenter() }
    FocusRing { control: art }
    IconButton {
        objectName: "devicePictureButton"
        visible: art.editable && (hover.hovered || art.activeFocus) && !menu.opened
        anchors.right: frame.right
        anchors.bottom: frame.bottom
        anchors.margins: Metrics.gap6
        size: Metrics.button26
        tone: "overlay"
        glyph: Icons.photo
        tip: I18n.tr("Change picture", I18n.rev)
        Accessible.role: Accessible.Button
        Accessible.name: tip
        Accessible.onPressAction: clicked()
        onClicked: art.openMenu(x, y + height)
    }
    Menu {
        id: menu
        objectName: "devicePictureMenu"
        entries: [
            { act: "choose", text: I18n.tr("Choose picture…", I18n.rev), glyph: Icons.photoPlus },
            { act: "generic", text: I18n.tr("Use the generic drawing", I18n.rev), glyph: Icons.deviceMobile, enabled: art.picture !== "" }
        ]
        onChosen: index => {
            if (entries[index].act === "generic") art.genericAsked()
            else SystemDialogs.pickFile(art.asker, I18n.tr("Choose a picture of your player", I18n.rev),
                JSON.stringify([{ name: I18n.tr("Pictures", I18n.rev), extensions: ["jpg", "jpeg", "png", "webp", "bmp"] }]))
        }
    }
    Connections {
        target: SystemDialogs
        enabled: art.editable
        function onChosen(asker, path) { if (asker === art.asker) art.pictureChosen(path) }
    }
}
