import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Components"

// The pause when the library falls short: one button per option the plugin
// sent, in its order, and filling says what it costs.
TestCase {
    id: test
    name: "ShortCard"
    when: windowShown
    visible: true
    width: 800
    height: 400
    property string chosen: ""
    ShortCard { id: card; width: 760; onChoose: option => test.chosen = option }

    function test_one_button_per_option_and_the_title_counts() {
        card.gap = { have: 41, want: 100, options: [{ key: "fill", via: "model", tokens: 5700 }, { key: "plugins" }, { key: "keep" }, { key: "stop" }] }
        compare(findChild(card, "slopShortTitle").text, "Your library is not enough for this list: 41 of 100.")
        verify(findChild(card, "slopShort_plugins") !== null)
        verify(findChild(card, "slopShort_more") === null, "no more calls left: not offered")
        verify(findChild(card, "slopShort_fill").text.indexOf("5,700 tokens") > 0, findChild(card, "slopShort_fill").text)
        verify(findChild(card, "slopShort_keep").text.indexOf("41") > 0)
        findChild(card, "slopShort_stop").clicked()
        compare(chosen, "stop")
    }
    function test_filling_by_sound_costs_nothing() {
        card.gap = { have: 88, want: 100, options: [{ key: "fill", via: "mood" }, { key: "keep" }, { key: "stop" }] }
        const fill = findChild(card, "slopShort_fill")
        verify(fill.text.indexOf("on this computer") > 0, fill.text)
        verify(fill.text.indexOf("tokens") < 0)
        compare(fill.kind, "primary")
        fill.clicked()
        compare(chosen, "fill")
    }
}
