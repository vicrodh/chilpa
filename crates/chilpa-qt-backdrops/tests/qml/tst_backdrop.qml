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
        SettingsModel.preferences = {"integrations.artistBackgrounds": "false"}; Prefs.rev++
        compare(model.active, false)
        SettingsModel.preferences = ({}); Prefs.rev++
        made.backdrop.name = ""
        compare(model.active, false)
    }

    // How much of a pixel is the picture's white and how much the page's own color.
    function share(pixel) { return (pixel.r - Theme.color.surfaceWindow.r) / (1 - Theme.color.surfaceWindow.r) }
    function test_the_page_covers_the_picture_under_the_text_and_at_its_edge() {
        const made = scene(), model = findChild(made.backdrop, "backdropModel") || made.backdrop.resources.find(item => item.objectName === "backdropModel")
        model.source = white
        tryCompare(made.backdrop, "ready", true)
        wait(Motion.networkSlide * 3)
        const shot = grabImage(made)
        // A fifth of white leaves the theme's text above 4.5 to 1.
        for (const x of [40, 240, 440]) for (const y of [90, 180, 260])
            verify(share(shot.pixel(x, y)) < 0.2, "at " + x + "," + y + " " + shot.pixel(x, y))
        verify(share(shot.pixel(780, 20)) > 0.5, "the picture shows at the top right")
        verify(share(shot.pixel(780, 418)) < 0.02, "and ends in the page")
    }
}
