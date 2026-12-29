pragma Singleton
import QtQuick

QtObject {
    signal said(string text, bool good)
    property int rev: 0
    property string mode: "system"
    property bool dark: true
    property bool systemDark: true
    property bool ambient: false
    property var palette: ({})
    function color(key, rev) { return palette[key] || "#808080" }
    function shadowColor(key, rev) { return "#404040" }
    function placeholder(index, rev) { return "#404040" }
    property string previewed: ""
    function previewAccent(hex) { previewed = hex; palette = Object.assign({}, palette, { accent: hex }); ++rev }
    function fixedFontFamily() { return "monospace" }
    function desktopPrefersDark() { return false }
}
