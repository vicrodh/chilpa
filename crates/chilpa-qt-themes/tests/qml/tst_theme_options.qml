import QtQuick
import QtTest
import app.chilpa.kit
import app.chilpa.themes
import "../../qml/Patterns"

// The theme's picker filters its list as QBZ's does, and the custom
// theme's options send what is edited: a colour while it is dragged, the
// write when the drag ends, the polarity and the seed.
TestCase {
    id: test
    name: "ThemeOptions"
    when: windowShown
    visible: true
    width: 900
    height: 900

    ThemePicker {
        id: picker
        options: ["Dark", "Nord", "Alucard", "Light", "Auto (dynamic)", "Custom"]
        values: ["dark", "nord", "alucard", "light", "auto", "custom"]
        value: "nord"
    }
    ThemeOptionsPanel { id: panel; y: 60; width: 800 }

    function init() {
        ThemeEditor.calls = []
        ThemeEditor.importAnswer = "user:sea"
        SystemDialogs.asked = []
        SystemDialogs.answer = "/themes/chosen.json"
        chosen.clear()
        ThemeEditor.doc = Object.assign({}, ThemeEditor.doc, { theme: "custom", filter: 0, favorites: [], imported: false })
    }
    SignalSpy { id: chosen; target: picker; signalName: "picked" }

    // Opens the menu of the theme's file and takes one of its lines.
    function takeFromMenu(line) {
        mouseClick(findChild(picker, "themeFile"))
        const menu = findChild(picker, "themeFile").data.map((d) => d.item).find((i) => i && i.objectName === "themeFileMenu")
        tryCompare(menu, "opened", true)
        menu.choose(line, 0)
        tryCompare(menu, "visible", false)
        return menu
    }

    function test_the_favorites_come_first_and_wear_a_heart() {
        const list = findChild(picker, "themeList")
        mouseClick(findChild(picker, "themeFavorite"))
        compare(ThemeEditor.calls, ["setFavorite nord true"])
        compare(list.values, ["nord", "dark", "alucard", "light", "auto", "custom"])
        compare(list.options[0], "Nord", "the names follow their themes")
        verify(list.glyphs[0] !== "" && list.glyphs[1] === "")
        ThemeEditor.setFavorite("light", true)
        compare(list.values.slice(0, 2), ["nord", "light"], "in the list's order, not the order they were marked")
        ThemeEditor.setFilter(2)
        compare(list.values, ["light", "alucard"], "first among the light ones too")
        ThemeEditor.setFilter(0)
        mouseClick(findChild(picker, "themeFavorite"))
        compare(list.values.slice(0, 2), ["light", "dark"])
    }

    function test_an_imported_theme_is_chosen_and_a_refused_file_changes_nothing() {
        takeFromMenu(0)
        compare(SystemDialogs.asked[0].kind, "file")
        compare(ThemeEditor.calls, ["import /themes/chosen.json"])
        compare(chosen.count, 1)
        compare(chosen.signalArguments[0][0], "user:sea")
        ThemeEditor.importAnswer = ""
        takeFromMenu(0)
        compare(chosen.count, 1, "nothing to choose")
    }

    function test_the_export_suggests_the_theme_s_name() {
        takeFromMenu(1)
        compare(SystemDialogs.asked[0].kind, "save")
        compare(SystemDialogs.asked[0].extra, "Nord.json")
        compare(ThemeEditor.calls, ["export /themes/chosen.json"])
    }

    function test_only_an_imported_theme_offers_to_be_deleted_and_asks_first() {
        compare(takeFromMenu(1).entries.length, 2)
        ThemeEditor.calls = []
        ThemeEditor.doc = Object.assign({}, ThemeEditor.doc, { imported: true })
        compare(takeFromMenu(2).entries.length, 3)
        compare(ThemeEditor.calls, [], "not before the answer")
        const dialog = findChild(picker, "themeFile").data.map((d) => d.item).find((i) => i && i.objectName === "themeDelete")
        tryCompare(dialog, "opened", true)
        dialog.confirmed()
        dialog.close()
        compare(ThemeEditor.calls, ["remove nord"])
        compare(chosen.signalArguments[0][0], "system")
        tryCompare(dialog, "visible", false)
    }

    function test_the_custom_theme_s_name_is_sent_once_it_is_typed() {
        const field = findChild(panel, "customName")
        field.focusInput()
        keyClick(Qt.Key_S)
        keyClick(Qt.Key_Return)
        compare(ThemeEditor.calls, ["name s"])
        compare(field.text, "", "a name that was not kept goes back")
    }

    function test_the_filter_cycles_and_keeps_only_its_themes() {
        const list = findChild(picker, "themeList")
        compare(list.values.length, 6, "every theme, with auto and custom")
        mouseClick(findChild(picker, "themeFilter"))
        compare(ThemeEditor.calls[0], "filter 1")
        compare(list.values, ["dark", "nord"], "the dark ones, without auto and custom")
        mouseClick(findChild(picker, "themeFilter"))
        compare(list.values, ["alucard", "light"], "the light ones")
    }

    function test_a_swatch_opens_the_picker_and_a_drag_edits_its_colour() {
        const custom = findChild(panel, "customOptions")
        verify(custom.visible)
        const pickerItem = findChild(panel, "colorPicker")
        verify(!pickerItem.visible, "closed until a swatch is opened")
        const swatches = []
        function collect(item) {
            if (item.objectName === "colorSwatch") swatches.push(item)
            for (let i = 0; i < item.children.length; i++) collect(item.children[i])
        }
        collect(custom)
        compare(swatches.length, 11)
        mouseClick(swatches[5])
        tryCompare(pickerItem, "visible", true)
        const shade = findChild(pickerItem, "pickerShade")
        // A press right after the swatch's click would be a double click.
        wait(Qt.styleHints.mouseDoubleClickInterval)
        mousePress(shade, shade.width - 2, 2)
        mouseRelease(shade, shade.width - 2, 2)
        verify(ThemeEditor.calls.some((c) => c.startsWith("color accent #")), JSON.stringify(ThemeEditor.calls))
        compare(ThemeEditor.calls[ThemeEditor.calls.length - 1], "flush", "the release writes it")
        mouseClick(swatches[5])
        tryCompare(pickerItem, "visible", false)
    }

    function test_the_polarity_and_the_seed_are_sent() {
        mouseClick(findChild(panel, "customDark"))
        compare(ThemeEditor.calls[0], "dark false")
        mouseClick(findChild(panel, "customSeed"))
        compare(ThemeEditor.calls[1], "seed")
    }

    function test_the_auto_box_offers_the_image_only_for_the_image_source() {
        ThemeEditor.doc = Object.assign({}, ThemeEditor.doc, { theme: "auto" })
        verify(findChild(panel, "autoOptions").visible)
        verify(!findChild(panel, "customOptions").visible)
        verify(!findChild(panel, "autoImage").visible)
        ThemeEditor.doc = Object.assign({}, ThemeEditor.doc, { auto: Object.assign({}, ThemeEditor.doc.auto, { source: 2 }) })
        tryCompare(findChild(panel, "autoImage"), "visible", true)
        mouseClick(findChild(panel, "autoRegenerate"))
        compare(ThemeEditor.calls[ThemeEditor.calls.length - 1], "regenerate")
    }
}
