import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Theme"

// Cards in as many columns as fit, all of one width that fills the row but
// never past a card's own.
Grid {
    id: grid
    columns: Math.max(1, Math.floor((width + Metrics.gridGap) / (TagsTheme.card + Metrics.gridGap)))
    readonly property real card: Math.min(CardLayout.cardWidth, Math.floor((width - Metrics.gridGap * (columns - 1)) / columns)) // derived: the columns and their gaps
    columnSpacing: Metrics.gridGap
    rowSpacing: Metrics.gridGap
}
