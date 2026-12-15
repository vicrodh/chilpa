import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.controls
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The loudness normalization aims at, under its switch in the playback
// options while it is on. It is the choice Settings keeps; the player reads
// it as each track starts.
Column {
    id: target
    objectName: "normalizationTarget"
    property var choices: ({value: "", values: [], options: []})
    function reload() { choices = JSON.parse(Controls.normalizeTargets() || "{}") }
    spacing: Metrics.gap4
    bottomPadding: Metrics.gap6

    Text {
        width: parent.width
        text: I18n.tr("Target loudness", I18n.rev)
        elide: Text.ElideRight
        font.pointSize: Type.small
        color: Theme.color.textSecondary
    }
    SelectField {
        objectName: "normalizationTargetField"
        width: parent.width
        options: target.choices.options || []
        values: target.choices.values || []
        value: target.choices.value || ""
        onPicked: chosen => { if (Controls.chooseNormalizeTarget(chosen)) target.reload() }
    }
}
