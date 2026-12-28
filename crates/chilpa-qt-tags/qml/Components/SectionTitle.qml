import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The title of a part of the page, and a line about it: beside it where both
// fit, under it otherwise.
Flow {
    id: head
    property string text
    property string detail
    spacing: Metrics.gap10
    Text {
        id: title
        width: Math.min(implicitWidth, head.width)
        text: head.text
        wrapMode: Text.WordWrap
        color: Theme.color.textPrimary
        font.pointSize: Type.section
        font.weight: Type.heading
        font.letterSpacing: Type.sectionTracking
        Accessible.role: Accessible.Heading
        Accessible.name: text
    }
    Text {
        visible: head.detail !== ""
        width: Math.min(implicitWidth, head.width)
        // On the title's line it sits on its foot.
        topPadding: title.width + head.spacing + implicitWidth <= head.width ? title.baselineOffset - bare.ascent : 0
        text: head.detail
        wrapMode: Text.WordWrap
        color: Theme.color.textSecondary
        font.pointSize: Type.meta
        FontMetrics { id: bare; font.pointSize: Type.meta }
    }
}
