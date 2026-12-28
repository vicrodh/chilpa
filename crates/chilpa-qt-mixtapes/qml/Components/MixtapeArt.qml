import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// A collection's cover: the listener's own, whole; or its items' covers; or,
// with none, the glyph of collections.
Item {
    id: art
    property string own
    property var covers: []
    property int tint: 0
    // A row's; at the head of a page, its card's.
    property int radius: Metrics.radiusRow
    property int glyphSize: Metrics.iconNav
    implicitWidth: Metrics.playlistCollage
    implicitHeight: implicitWidth

    Rectangle {
        anchors.fill: parent
        visible: !chosen.ready && art.covers.length === 0
        radius: art.radius
        color: Theme.color.fillField
        Icon { anchors.centerIn: parent; glyph: Icons.stack2; size: art.glyphSize; color: Theme.color.textSecondary }
    }
    CoverCollage {
        anchors.fill: parent
        visible: !chosen.ready
        covers: art.covers
        radius: art.radius
        tint: art.tint
    }
    ArtTile {
        id: chosen
        anchors.fill: parent
        visible: ready
        radius: art.radius
        contain: true
        source: LocalPaths.toUrl(art.own)
    }
}
