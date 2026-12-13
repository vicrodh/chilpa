import QtQuick
import app.chilpa
import app.chilpa.kit
import "../Theme"
import "../Primitives"

Flow {
    id: line
    objectName: "albumGenreLine"
    property var document: ({})
    property bool contrasted: false
    readonly property var entries: (document.items || []).slice(0, Metrics.discoveryPreview)
    readonly property bool hasMore: document.hasMore === true || (document.total || (document.items || []).length) > entries.length
    readonly property bool shown: entries.length > 0 || hasMore || !!document.error
    // What its chips take on one line, for a row of chips that holds more than them.
    readonly property real naturalWidth: { let wide = -spacing; for (const chip of children) if (chip.visible && chip.implicitWidth > 0) wide += chip.implicitWidth + spacing; return Math.max(0, wide) }
    signal moreRequested()
    visible: shown
    spacing: Metrics.gap6
    Repeater {
        model: line.entries
        PillButton {
            required property var modelData
            objectName: "albumGenre:" + modelData.name
            maximumWidth: line.width
            text: modelData.name
            kind: line.contrasted ? "backdrop" : "secondary"
            compact: true
            onClicked: Navigation.goKey("genres", modelData.key)
        }
    }
    PillButton {
        objectName: "albumGenresMore"
        visible: line.hasMore || !!line.document.error
        maximumWidth: line.width
        text: line.document.error ? I18n.tr("Could not read genres", I18n.rev) : I18n.tr("More genres", I18n.rev)
        kind: line.contrasted ? "backdrop" : "secondary"
        compact: true
        onClicked: line.moreRequested()
    }
}
