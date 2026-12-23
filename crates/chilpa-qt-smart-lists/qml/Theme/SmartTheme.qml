pragma Singleton
import QtQuick

// The smart playlists' own values, where the kit has no token of the size.
QtObject {
    // The editor's width and the columns of a rule: what it asks about, how
    // it compares, and the least its value takes.
    readonly property int editorWide: 780
    readonly property int fieldWide: 150
    readonly property int operatorWide: 170
    readonly property int valueWide: 200
    // A number, a date and the short choices of the bounds.
    readonly property int numberWide: 78
    readonly property int dateWide: 112
    readonly property int boundWide: 170
    // How long the typing rests before the rules are tried.
    readonly property int previewRest: 300
    // How many lists show before the block scrolls: beside the playlists,
    // and in the manager.
    readonly property int sidebarRows: 6
    readonly property int managerRows: 4
    readonly property real sidebarShare: 0.4
}
