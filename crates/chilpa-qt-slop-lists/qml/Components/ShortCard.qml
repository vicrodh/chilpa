import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The list fell short after the replacements, in every place it searched:
// the request waits for the listener and asks nothing more until one option
// is chosen. Only the options that make sense come, in a fixed order
// (`short.options`).
Rectangle {
    id: card
    // {have, want, library, sources: [names], options: [{key, via, tokens}]}
    property var gap: ({})
    property bool busy: false
    signal choose(string option)

    readonly property int missing: Math.max(0, (gap.want || 0) - (gap.have || 0))
    // Where it looked: the library unless the plugin says it was left out,
    // and each source by name.
    readonly property string places: (gap.library === false ? [] : [I18n.tr("your library", I18n.rev)]).concat(gap.sources || []).join(", ")
    function label(option) {
        if (option.key === "fill") return option.via === "mood"
            ? I18n.trArgs("Fill {} with similar · on this computer", [card.missing], I18n.rev)
            : I18n.trArgs("Fill {} with similar · about {} tokens", [card.missing, Number(option.tokens || 0).toLocaleString(Qt.locale(), "f", 0)], I18n.rev)
        if (option.key === "plugins") return I18n.tr("Search my plugins", I18n.rev)
        if (option.key === "more") return I18n.tr("Ask the model for more", I18n.rev)
        if (option.key === "keep") return I18n.trArgs("Keep {}", [card.gap.have || 0], I18n.rev)
        return I18n.tr("Stop", I18n.rev)
    }

    implicitHeight: body.implicitHeight + Metrics.gap16 * 2 // derived: padding above and below
    radius: Metrics.radiusPanel
    color: Theme.color.surfacePanel
    border.color: Theme.color.statusWarning

    Column {
        id: body
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: Metrics.gap16 }
        spacing: Metrics.gap8
        Row {
            spacing: Metrics.gap8
            Icon { glyph: Icons.alertTriangle; size: Metrics.iconSm; color: Theme.color.statusWarning; anchors.verticalCenter: parent.verticalCenter }
            Text {
                objectName: "slopShortTitle"
                text: I18n.trArgs("Only {} of {} found for this list.", [card.gap.have || 0, card.gap.want || 0], I18n.rev)
                color: Theme.color.textPrimary
                font.pixelSize: Type.body
                font.weight: Type.semibold
            }
        }
        Text {
            width: body.width
            wrapMode: Text.WordWrap
            objectName: "slopShortPlaces"
            text: I18n.trArgs("Searched {}, with replacement rounds. Nothing more is asked until you choose.", [card.places], I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        Flow {
            width: body.width
            spacing: Metrics.gap8
            Repeater {
                model: card.gap.options || []
                delegate: PillButton {
                    required property var modelData
                    required property int index
                    objectName: "slopShort_" + modelData.key
                    kind: index === 0 ? "primary" : "secondary"
                    enabled: !card.busy
                    text: card.label(modelData)
                    onClicked: card.choose(modelData.key)
                }
            }
        }
    }
}
