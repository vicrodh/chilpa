import QtQuick
import "../Theme"
import "../Theme/TextLinks.js" as TextLinks

// A title with independently linked featured and optional composer credits:
// the credit keeps up to a third of the width, the title
// the rest, and each elides on its own.
Item {
    id: line
    property string title
    property string credit
    property string composer
    // What a list says of the track, last.
    property string note
    readonly property string beside: [credit, composer, note].filter(Boolean).join(" · ")
    property bool richCredits: false
    // Cut at the column with links or without, so they come and go unseen.
    property bool cutCredits: richCredits
    function linkAt(from, x, y) {
        const point = creditText.mapFromItem(from, x, y)
        return creditText.visible ? creditText.linkAt(point.x, point.y) : ""
    }
    property bool explicitContent: false
    property bool aiGenerated: false
    property real titleSize: Type.row
    property int titleWeight: Type.regular
    property color titleColor: Theme.color.textPrimary
    readonly property real spacing: Metrics.gap6
    readonly property real advisoryWidth: advisory.active ? advisory.width + line.spacing : 0
    implicitWidth: titleText.implicitWidth + advisoryWidth + (creditText.visible ? line.spacing + creditText.implicitWidth : 0)
    implicitHeight: Math.max(titleText.implicitHeight, creditText.implicitHeight)

    Text {
        id: titleText
        objectName: "creditedText"
        width: Math.max(0, Math.min(implicitWidth, line.width - line.advisoryWidth - (creditText.visible ? Math.min(creditText.implicitWidth, line.width / 3) + line.spacing : 0))) // derived: the credit keeps up to a third
        text: line.title
        textFormat: Text.PlainText
        elide: Text.ElideRight
        font.pointSize: line.titleSize
        font.weight: line.titleWeight
        color: line.titleColor
    }
    Loader {
        id: advisory
        active: line.explicitContent || line.aiGenerated
        x: titleText.width + line.spacing
        anchors.verticalCenter: titleText.verticalCenter
        sourceComponent: ContentBadges { explicitContent: line.explicitContent; aiGenerated: line.aiGenerated }
    }
    Text {
        id: creditText
        x: titleText.width + line.advisoryWidth + line.spacing
        objectName: "titleCredit"
        visible: line.beside !== ""
        width: Math.max(0, line.width - x)
        anchors.baseline: titleText.baseline
        // Rich text takes the color of each anchor from its markup, not from linkColor, and does
        // not elide: the markup carries the row's color and the text is cut at its column.
        text: line.richCredits ? TextLinks.render(line.beside, "", color, color) : line.beside
        textFormat: line.richCredits ? Text.RichText : Text.PlainText
        clip: line.cutCredits && contentWidth > width
        elide: line.cutCredits ? Text.ElideNone : Text.ElideRight
        font.pointSize: Type.meta
        color: Theme.color.textTertiary
    }
}
