import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.controls
import app.chilpa.dsp
import "../../qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The bar's two rows of buttons keep their places at any width and leave the
// card what is between them. The details of a record open from its page.
TestCase {
    id: suite
    name: "PlayerBarRoom"
    when: windowShown
    visible: true
    width: 1920
    height: 400

    Component { id: factory; PlayerBar { y: 200 } }
    property var bar: null

    function init() {
        PlayerLayout.mode = "floating"; SettingsModel.extraControls = true; Dsp.available = false;
        Player.title = "Concierto de Aranjuez: II. Adagio (Live at the Palau de la Música, 1984)"; Player.artist = "Orquesta"; Player.album = "Rodrigo"; Player.qualityTier = 3
        failOnWarning(/loop detected/)
        bar = createTemporaryObject(factory, suite, { width: 900 })
        waitForRendering(bar)
    }
    function cleanup() {
        PlayerLayout.mode = "floating"; SettingsModel.extraControls = false; Dsp.available = false;
        Player.title = "Fixture track"; Player.artist = "Fixture artist"; Player.album = "Fixture album"; Player.qualityTier = 2
        I18n.choose("en")
    }
    // A row lays itself out before the next frame.
    function settle() { for (const name of ["playerRepeat", "playerViewMode"]) findChild(bar, name).parent.forceLayout() }
    // The buttons drawn in the row `name` is in, from left to right: `[what,
    // x in the bar, width]`. Narrow, the two rows cross each other.
    function buttons(name) {
        const found = []
        const walk = item => {
            for (const child of item.children) {
                if (!child.visible) continue
                if (child.tip !== undefined && child.glyph !== undefined) found.push([child.objectName || child.tip, child.mapToItem(bar, 0, 0).x, child.width])
                else walk(child)
            }
        }
        walk(findChild(bar, name).parent)
        return found.sort((a, b) => a[1] - b[1])
    }
    // Both rows, from each end of the bar to the card.
    function laid(gap) {
        const card = findChild(bar, "playerCover").parent
        const said = "at " + bar.width
        let x = Metrics.playerPadLeft
        for (const [name, left, width] of buttons("playerRepeat")) { compare(left, x, name + " " + said); x += width + Metrics.gap4 }
        compare(card.x, x - Metrics.gap4 + gap, "the card's start " + said)
        x = bar.width - Metrics.playerPadRight
        for (const [name, left, width] of buttons("playerViewMode").reverse()) {
            compare(left, x - width, name + " " + said)
            x -= width + Metrics.gap4
        }
        compare(card.x + card.width, x + Metrics.gap4 - gap, "the card's end " + said)
    }

    // Windows from 960 to 1920 px leave the floating bar from 412 to 1678,
    // by whether the right column is open, and a docked one the window less
    // its gaps.
    function test_the_rows_keep_their_places_data() {
        const cases = []
        for (const language of ["en", "de"]) for (const mode of ["floating", "bottom"]) for (const dsp of [false, true]) for (const extra of [true, false])
            cases.push({ tag: [language, mode, dsp ? "dsp" : "plain", extra ? "extra" : "few"].join(" "), language: language, mode: mode, dsp: dsp, extra: extra })
        return cases
    }
    function test_the_rows_keep_their_places(data) {
        I18n.choose(data.language)
        PlayerLayout.mode = data.mode; Dsp.available = data.dsp; SettingsModel.extraControls = data.extra
        for (let width = 412; width <= 1904; width += 23) {
            bar.width = width
            settle()
            laid(data.mode === "floating" ? Metrics.gap10 : Metrics.modalInset)
        }
        compare(findChild(bar, "playerDetails"), null)
    }
}
