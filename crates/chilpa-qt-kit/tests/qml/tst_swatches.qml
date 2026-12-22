import QtQuick
import QtTest
import app.chilpa.kit
import "../../qml/Primitives"

// The accents: a family draws the shade of the kind of theme in use, and the
// last one is the user's own color.
TestCase {
    id: test
    name: "Swatches"
    when: windowShown
    visible: true
    width: 400; height: 60
    property var picks: []
    Swatches {
        id: row
        colors: ["", "#2F7D4F/#4FB477", "#3DAEE9", "own"]
        values: ["", "green", "#3DAEE9", "own"]
        onPicked: (value) => test.picks.push(value)
    }
    function init() { picks = []; row.value = ""; ThemeModel.dark = true }
    function cleanup() { ThemeModel.dark = true }
    function swatch(at) { return row.children.filter(c => c.objectName === "swatch")[at] }
    function test_a_family_follows_the_theme() {
        verify(Qt.colorEqual(swatch(1).shade, "#4FB477"))
        ThemeModel.dark = false
        verify(Qt.colorEqual(swatch(1).shade, "#2F7D4F"))
        verify(Qt.colorEqual(swatch(2).shade, "#3DAEE9"))
    }
    function test_only_an_unlisted_color_is_the_users_own() {
        verify(swatch(0).chosen)
        verify(!swatch(3).chosen, "the theme's accent is not the user's")
        row.value = "green"
        verify(swatch(1).chosen && !swatch(3).chosen)
        row.value = "#123456"
        verify(swatch(3).chosen)
        verify(Qt.colorEqual(swatch(3).shade, "#123456"))
    }
    function test_each_one_says_its_value() {
        mouseClick(swatch(1))
        mouseClick(swatch(3))
        compare(picks, ["green", "own"])
    }
}
