import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// What the manager says when a tab has nothing to list, or nothing that
// matches the search, as QBZ's empty state draws it
// (controls/QbzEmptyState.qml): a faded icon, 14 below it the title in a
// section's size and a regular weight, 6 below that the explanation.
Column {
    id: empty
    property string glyph
    property string glyphFamily
    property string title
    property string detail
    spacing: 0

    Icon {
        anchors.horizontalCenter: parent.horizontalCenter
        glyph: empty.glyph
        iconFamily: empty.glyphFamily
        size: BlacklistTheme.emptyGlyph
        opacity: BlacklistTheme.emptyFaded
        color: Theme.color.textTertiary
    }
    Item { width: 1; height: Metrics.gap14 }
    Text {
        objectName: "blacklistEmptyTitle"
        anchors.horizontalCenter: parent.horizontalCenter
        text: empty.title
        textFormat: Text.PlainText
        font.pointSize: Type.heroTitle
        font.weight: Type.regular
        color: Theme.color.textTertiary
    }
    Item { visible: empty.detail !== ""; width: 1; height: Metrics.gap6 }
    Text {
        visible: empty.detail !== ""
        width: Math.min(implicitWidth, empty.parent ? empty.parent.width : implicitWidth)
        anchors.horizontalCenter: parent.horizontalCenter
        text: empty.detail
        textFormat: Text.PlainText
        horizontalAlignment: Text.AlignHCenter
        wrapMode: Text.WordWrap
        font.pointSize: Type.body
        color: Theme.color.textTertiary
    }
}
