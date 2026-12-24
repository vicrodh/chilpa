import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/backdrops/qml/Components"

TestCase {
    id: test
    name: "Backdrop"
    when: windowShown
    visible: true
    width: 800
    height: 420

    // All white: the worst a picture can be under light text.
    readonly property string white: "data:image/svg+xml;utf8,<svg xmlns='http://www.w3.org/2000/svg' width='1280' height='720'><rect width='1280' height='720' fill='white'/></svg>"

    Component {
        id: factory
        Rectangle {
            property alias backdrop: backdrop
            anchors.fill: parent
            color: Theme.color.surfaceWindow
            Backdrop { id: backdrop; anchors.fill: parent; name: "Johann Sebastian Bach" }
        }
    }
    function scene() {
        const made = createTemporaryObject(factory, test)
        verify(made)
        return made
    }
    function cleanup() { SettingsModel.preferences = ({}); Prefs.rev++ }

    function test_asks_only_while_the_page_shows_and_the_setting_is_on() {
        const made = scene(), model = findChild(made.backdrop, "backdropModel") || made.backdrop.resources.find(item => item.objectName === "backdropModel")
        verify(model)
        compare(model.active, true)
        made.backdrop.shown = false
        compare(model.active, false)
        made.backdrop.shown = true
        SettingsModel.preferences = {"appearance.artistBackgrounds": "false"}; Prefs.rev++
        compare(model.active, false)
        SettingsModel.preferences = ({}); Prefs.rev++
        made.backdrop.name = ""
        compare(model.active, false)
    }

    function over(ink, under) { return Qt.rgba(ink.r * ink.a + under.r * (1 - ink.a), ink.g * ink.a + under.g * (1 - ink.a), ink.b * ink.a + under.b * (1 - ink.a), 1) }
    function light(c) { const part = v => v <= 0.04045 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); return 0.2126 * part(c.r) + 0.7152 * part(c.g) + 0.0722 * part(c.b) }
    function contrast(a, b) { const x = light(a), y = light(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05) }
    function test_the_words_are_read_over_the_worst_picture_data() {
        return [
            { tag: "dark", dark: true, page: "#1e1e2e", ink: "#d1ffffff", picture: "white" },
            { tag: "light", dark: false, page: "#eff1f5", ink: "#4c4f69", picture: "black" },
        ]
    }
    function test_the_words_are_read_over_the_worst_picture(data) {
        const before = [ThemeModel.palette, ThemeModel.dark]
        ThemeModel.palette = { "surface.window": data.page }; ThemeModel.dark = data.dark; ThemeModel.rev++
        const made = scene(), model = findChild(made.backdrop, "backdropModel") || made.backdrop.resources.find(item => item.objectName === "backdropModel")
        const page = Qt.color(data.page), ink = Qt.color(data.ink), worst = Qt.color(data.picture)
        verify(Qt.colorEqual(Theme.color.surfaceWindow, page))
        model.source = white.replace("fill='white'", "fill='" + data.picture + "'")
        tryCompare(made.backdrop, "ready", true)
        wait(Motion.networkSlide * 3)
        const shot = grabImage(made)
        const share = pixel => (pixel.r - page.r) / (worst.r - page.r)
        // The words of a head run to its right edge.
        for (const x of [40, 240, 440, 640, 780]) for (const y of [40, 90, 180, 260]) {
            const under = shot.pixel(x, y)
            verify(contrast(over(ink, under), under) >= 4.5, "at " + x + "," + y + " " + under + " " + contrast(over(ink, under), under))
        }
        verify(share(shot.pixel(780, 20)) > 0.15, "the picture shows at the top right " + share(shot.pixel(780, 20)))
        verify(share(shot.pixel(780, 418)) < 0.03, "and ends in the page")
        ThemeModel.palette = before[0]; ThemeModel.dark = before[1]; ThemeModel.rev++
    }
}
