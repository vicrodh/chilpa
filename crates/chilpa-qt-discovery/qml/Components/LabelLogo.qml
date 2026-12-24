import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// The logo of a record label, or the glyph of one while there is none. The
// picture comes three wide by two high, on a ground of its own.
ArtTile {
    id: logo
    property string name: ""
    property bool activeImages: visible
    readonly property string credit: [found.credit, found.page].filter(Boolean).join("\n")
    implicitHeight: Math.round(width * 2 / 3) // derived: the shape of the picture
    radius: Metrics.radiusControl
    fallbackGlyph: Icons.building
    source: activeImages ? found.source : ""
    Accessible.ignored: true
    PortraitModel {
        id: found
        objectName: "labelLogo"
        label: true
        name: logo.name
        active: logo.activeImages
    }
    HoverHandler { onHoveredChanged: hovered && logo.credit !== "" ? TipState.show(logo.credit, logo) : TipState.hide(logo) }
    onActiveImagesChanged: if (!activeImages) TipState.hide(logo)
    Component.onDestruction: TipState.hide(logo)
}
