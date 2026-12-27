import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The one line that says what Moods would add, until it is sent away.
Flow {
    id: line
    signal seen()
    signal sentAway()
    spacing: Metrics.gap10
    Icon { height: see.height; glyph: Icons.waveSine; size: Metrics.iconMd; color: Theme.color.textSecondary }
    Text {
        width: Math.min(implicitWidth, line.width - Metrics.iconMd - line.spacing)
        height: Math.max(see.height, contentHeight)
        verticalAlignment: Text.AlignVCenter
        wrapMode: Text.WordWrap
        text: I18n.tr("Moods can suggest tags by how your music sounds.", I18n.rev)
        color: Theme.color.textSecondary
        font.pointSize: Type.row
    }
    PagePill { id: see; objectName: "moodsSee"; kind: "ghost"; text: I18n.tr("See Moods", I18n.rev); onClicked: line.seen() }
    PagePill { objectName: "moodsNever"; kind: "ghost"; text: I18n.tr("Don't show again", I18n.rev); subject: "Moods"; onClicked: line.sentAway() }
}
