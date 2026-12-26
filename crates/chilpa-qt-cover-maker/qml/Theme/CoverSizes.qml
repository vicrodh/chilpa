pragma Singleton
import QtQuick

// The measures of the cover maker's dialog, as its design has them.
QtObject {
    readonly property int dialog: 840
    readonly property int preview: 330
    readonly property int look: 88
    readonly property int looksAcross: 4
    readonly property int picture: 38
    readonly property int swatchWide: 38
    readonly property int swatchTall: 30
    readonly property int swatchDot: 10
    readonly property int mark: 14
    readonly property int ring: 2
    // The side of the file a cover is kept as.
    readonly property int file: 1024
    // How faint a picture left out of the cover is.
    readonly property real leftOut: 0.35
}
