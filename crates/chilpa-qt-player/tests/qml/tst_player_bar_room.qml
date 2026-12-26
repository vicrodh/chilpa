import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.controls
import app.chilpa.details
import app.chilpa.dsp
import "../../qml/Patterns"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The bar's button for the details comes last in the room: where the song's
// card could not keep its minimum with it, the bar is as if it did not exist.
TestCase {
    id: suite
    name: "PlayerBarRoom"
    when: windowShown
    visible: true
    width: 1920
    height: 400

    Component { id: factory; PlayerBar { y: 200 } }
    property var bar: null
    property int turns: 0

    function init() {
        PlayerLayout.mode = "floating"; SettingsModel.extraControls = true; Dsp.available = false; Details.open = false
        Player.title = "Concierto de Aranjuez: II. Adagio (Live at the Palau de la Música, 1984)"; Player.artist = "Orquesta"; Player.album = "Rodrigo"; Player.qualityTier = 3
        failOnWarning(/loop detected/)
        bar = createTemporaryObject(factory, suite, { width: 900 })
        waitForRendering(bar)
    }
    function cleanup() {
        PlayerLayout.mode = "floating"; SettingsModel.extraControls = false; Dsp.available = false; Details.open = false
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
    // The rows as they are without the details: from each end of the bar and
    // at the same distance, `shift` further from the end after the card.
    function laid(gap) {
        const card = findChild(bar, "playerCover").parent
        const shown = findChild(bar, "playerDetails").visible
        const said = "at " + bar.width + (shown ? " with the details" : "")
        let x = Metrics.playerPadLeft
        for (const [name, left, width] of buttons("playerRepeat")) { compare(left, x, name + " " + said); x += width + Metrics.gap4 }
        compare(card.x, x - Metrics.gap4 + gap, "the card's start " + said)
        x = bar.width - Metrics.playerPadRight
        for (const [name, left, width] of buttons("playerViewMode").filter(button => button[0] !== "playerDetails").reverse()) {
            if (shown && name === I18n.tr("Lyrics")) {
                compare(left, x - width, name + " " + said)
                x -= width + Metrics.gap4
                compare(findChild(bar, "playerDetails").mapToItem(bar, 0, 0).x, x - Metrics.button28, "the details " + said)
                x -= Metrics.button28 + Metrics.gap4
                continue
            }
            compare(left, x - width, name + " " + said)
            x -= width + Metrics.gap4
        }
        compare(card.x + card.width, x + Metrics.gap4 - gap, "the card's end " + said)
        if (shown) verify(card.width >= Metrics.playerCardMin, "the card has " + card.width + " " + said)
        else verify(card.width - Metrics.button28 - Metrics.gap4 < Metrics.playerCardMin, "there was room for it " + said)
        return shown
    }

    // Windows from 960 to 1920 px leave the floating bar from 412 to 1678,
    // by whether the right column is open, and a docked one the window less
    // its gaps.
    function test_the_only_difference_is_the_button_and_its_room_data() {
        const cases = []
        for (const language of ["en", "de"]) for (const mode of ["floating", "bottom"]) for (const dsp of [false, true]) for (const extra of [true, false])
            cases.push({ tag: [language, mode, dsp ? "dsp" : "plain", extra ? "extra" : "few"].join(" "), language: language, mode: mode, dsp: dsp, extra: extra })
        return cases
    }
    function test_the_only_difference_is_the_button_and_its_room(data) {
        I18n.choose(data.language)
        PlayerLayout.mode = data.mode; Dsp.available = data.dsp; SettingsModel.extraControls = data.extra
        let with_it = 0, without = 0
        for (let width = 412; width <= 1904; width += 23) {
            bar.width = width
            settle()
            laid(data.mode === "floating" ? Metrics.gap10 : Metrics.modalInset) ? ++with_it : ++without
        }
        verify(with_it > 0 && without > 0)
    }

    // The button is turned once in each direction and at the same width.
    function test_a_slow_resize_turns_it_once_each_way() {
        const button = findChild(bar, "playerDetails")
        bar.width = 600; settle()
        verify(!button.visible)
        turns = 0
        const count = () => ++turns
        button.visibleChanged.connect(count)
        let shown = 0, gone = 0
        for (let width = 600; width <= 1000; width += 0.5) { bar.width = width; if (!shown && button.visible) shown = width; compare(button.visible, shown > 0, "at " + width) }
        compare(turns, 1)
        for (let width = 1000; width >= 600; width -= 0.5) { bar.width = width; if (!gone && !button.visible) gone = width; compare(button.visible, gone === 0, "at " + width) }
        compare(turns, 2)
        verify(shown > 600 && gone > 600 && shown - gone === 0.5, "shown from " + shown + ", gone at " + gone)
        bar.width = shown; settle()
        compare(findChild(bar, "playerCover").parent.width, Metrics.playerCardMin)
        button.visibleChanged.disconnect(count)
    }

    function test_another_control_takes_its_room_and_gives_it_back() {
        const button = findChild(bar, "playerDetails")
        bar.width = 830; settle()
        verify(button.visible)
        turns = 0
        const count = () => ++turns
        button.visibleChanged.connect(count)
        for (let time = 1; time <= 3; ++time) {
            Dsp.available = true; settle()
            verify(!button.visible); laid(Metrics.gap10)
            Dsp.available = false; settle()
            verify(button.visible); laid(Metrics.gap10)
            compare(turns, 2 * time)
        }
        // Few controls: the volume leaves where the button could still be.
        SettingsModel.extraControls = false; bar.width = 740; settle()
        verify(button.visible)
        for (let width = 740; width >= 640; --width) { bar.width = width; settle(); laid(Metrics.gap10) }
        verify(!button.visible)
        button.visibleChanged.disconnect(count)
    }

    function test_an_open_panel_does_not_bring_the_button() {
        const button = findChild(bar, "playerDetails")
        bar.width = 476; Details.open = true; settle()
        verify(!button.visible)
        bar.width = 900; settle()
        verify(button.visible && button.checked)
    }
}
