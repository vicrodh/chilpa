import QtQuick
import QtTest
import app.chilpa.kit
import app.chilpa.themes
import "../../qml/Patterns"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// The user's own accent: shown while it is dragged, written once at the end,
// and the row of accents that opens and closes its picker.
TestCase {
    id: test
    name: "AccentPanel"
    when: windowShown
    visible: true
    width: 800; height: 700
    property var commits: []
    property var writes: []
    AccentPanel { id: panel; width: 600; onCommitted: (hex) => test.commits.push(hex) }
    QtObject { id: page; property string editingServerKey: ""; function set(key, value) { test.writes.push([key, value]) } }
    SettingsRow {
        id: row
        y: 320; width: 700
        rowKind: 1; key: "appearance.accent"; title: "Accent"; description: ""; control: "swatches"; action: ""; value: ""
        options: ["", "#3DAEE9", "own"]; optionValues: ["", "#3DAEE9", "own"]; marks: []; page: page
        themeOptions: Component { AccentPanel {} }
    }
    Flickable {
        id: settings
        y: 480; width: 700; height: 200
        contentHeight: 900
        AccentPanel { id: listed; width: 600; onCommitted: (hex) => test.commits.push(hex) }
    }
    function init() { commits = []; writes = []; ThemeModel.previewed = ""; row.ownColor = false }
    function collect(item, name, out) {
        if (item.objectName === name) out.push(item)
        for (const child of item.children) collect(child, name, out)
        return out
    }
    function test_a_drag_previews_and_writes_once() {
        const hue = findChild(panel, "pickerHue")
        mousePress(hue, 20, 5)
        for (let x = 40; x < 200; x += 20) mouseMove(hue, x, 5)
        verify(ThemeModel.previewed !== "")
        compare(commits.length, 0, "nothing is written while it moves")
        mouseRelease(hue, 180, 5)
        compare(commits.length, 1)
        compare(commits[0], ThemeModel.previewed)
    }
    function test_a_drag_down_picks_and_does_not_scroll_the_settings() {
        const hue = findChild(listed, "pickerHue")
        settings.contentY = Math.max(0, hue.mapToItem(settings.contentItem, 0, 0).y - 40)
        const held = settings.contentY
        mousePress(hue, 20, 5)
        for (let y = 10; y < 130; y += 15) mouseMove(hue, 60, y)
        compare(commits.length, 0, "still being picked")
        mouseRelease(hue, 60, 130)
        compare(settings.contentY, held)
        compare(commits.length, 1)
    }
    function test_a_text_that_is_no_color_is_not_written() {
        panel.commit("#12345g")
        panel.commit("")
        compare(commits.length, 0)
        panel.commit("#12AB9f")
        compare(commits, ["#12AB9f"])
    }
    function test_the_pencil_opens_the_picker_without_changing_the_accent() {
        const closed = row.implicitHeight
        const swatches = collect(row, "swatch", [])
        compare(swatches.length, 3)
        mouseClick(swatches[2])
        verify(row.implicitHeight > closed)
        verify(findChild(row, "accentPicker"))
        compare(writes.length, 0)
        mouseClick(swatches[2])
        compare(row.implicitHeight, closed)
        mouseClick(swatches[2])
        mouseClick(swatches[1])
        compare(row.implicitHeight, closed, "another accent closes it")
        compare(writes, [["appearance.accent", "#3DAEE9"]])
    }
}
