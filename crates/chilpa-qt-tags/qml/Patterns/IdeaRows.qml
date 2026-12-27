import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Theme"
import "../Components"

// Ideas for the tags there are, or for moods that are none yet, a line each:
// in two columns where there is the room.
Column {
    id: rows
    property string title
    property var ideas: []
    property int visit: 0
    // What was answered, by key.
    property var answers: ({})
    signal sent(string key)
    readonly property int columns: Math.max(1, Math.floor((width + Metrics.gap24) / (TagsTheme.ideaLeast + Metrics.gap24)))

    spacing: Metrics.gap12
    SectionTitle { width: rows.width; text: rows.title }
    Grid {
        width: rows.width
        columns: rows.columns
        columnSpacing: Metrics.gap24
        Repeater {
            model: rows.ideas
            delegate: IdeaRow {
                required property var modelData
                objectName: "idea:" + modelData.key
                width: (rows.width - Metrics.gap24 * (rows.columns - 1)) / rows.columns // derived: the columns and their gaps
                idea: modelData; visit: rows.visit; result: rows.answers[modelData.key] || null
                onSent: key => rows.sent(key)
            }
        }
    }
}
