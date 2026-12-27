import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// A collection's cover on a row: the listener's own, whole; or its items'
// covers; or, with none, the glyph of collections.
Item {
    id: art
    property string own
    property var covers: []
    property int tint: 0
    implicitWidth: Metrics.playlistCollage
    implicitHeight: implicitWidth

    Rectangle {
        anchors.fill: parent
        visible: !chosen.ready && art.covers.length === 0
        radius: Metrics.radiusRow
        color: Theme.color.fillField
        Icon { anchors.centerIn: parent; glyph: Icons.stack2; size: Metrics.iconNav; color: Theme.color.textSecondary }
    }
    CoverCollage {
        anchors.fill: parent
        visible: !chosen.ready
        covers: art.covers
        tint: art.tint
    }
    ArtTile {
        id: chosen
        anchors.fill: parent
        visible: ready
        radius: Metrics.radiusRow
        contain: true
        source: LocalPaths.toUrl(art.own)
    }
}
