import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Patterns"

// The request panel: the count stays inside its mode's bounds, the request
// inside 500 characters, and Start sends exactly what was chosen.
TestCase {
    id: test
    name: "AskPanel"
    when: windowShown
    visible: true
    width: 900
    height: 800
    property var sent: null
    AskPanel {
        id: ask
        width: 760
        options: ({ provider_name: "Anthropic", modes: { playlist: [10, 200], songs: [5, 30], albums: [3, 24] } })
        sources: [{ id: "com.test.cloud", name: "Cloud" }]
        onStart: request => test.sent = request
    }
    function init() { sent = null; ask.choose("playlist"); ask.from = "library"; ask.onlyNew = false; ask.prompt = "" }
    function press(name, times) { for (let i = 0; i < times; ++i) findChild(ask, name).clicked() }

    function test_each_mode_keeps_its_bounds() {
        const cases = [["playlist", 10, 200], ["songs", 5, 30], ["albums", 3, 24]]
        for (const [mode, low, high] of cases) {
            ask.choose(mode)
            press("slopLess", 100)
            compare(ask.count, low, mode)
            verify(!findChild(ask, "slopLess").enabled)
            press("slopMore", 100)
            compare(ask.count, high, mode)
            verify(!findChild(ask, "slopMore").enabled)
        }
    }
    function test_the_request_holds_at_most_500_characters() {
        ask.prompt = "a".repeat(600)
        compare(ask.prompt.length, 500)
        compare(findChild(ask, "slopChars").text, "500 / 500")
    }
    function test_only_what_i_do_not_have_is_offered_outside_the_library() {
        const toggle = findChild(ask, "slopOnlyNew")
        verify(!toggle.parent.visible, "the library is what I have")
        findChild(ask, "slopFrom_any").clicked()
        verify(toggle.parent.visible)
        findChild(ask, "slopFrom_com.test.cloud").clicked()
        verify(toggle.parent.visible)
    }
    function test_start_sends_the_exact_request() {
        verify(!findChild(ask, "slopStart").enabled, "nothing asked yet")
        findChild(ask, "slopExample0").clicked()
        ask.choose("songs")
        press("slopMore", 1)
        findChild(ask, "slopFrom_com.test.cloud").clicked()
        findChild(ask, "slopOnlyNew").toggled(true)
        findChild(ask, "slopStart").clicked()
        compare(JSON.stringify(sent), JSON.stringify({ mode: "songs", count: 15, from: { kind: "source", source: "com.test.cloud" }, only_new: true,
            prompt: "Make me a playlist of the 100 metal hits of the 80s" }))
    }
    function test_the_library_never_asks_only_new() {
        ask.prompt = "jazz"
        ask.onlyNew = true
        findChild(ask, "slopStart").clicked()
        compare(sent.from.kind, "library")
        compare(sent.only_new, false)
    }
    function test_a_recent_request_fills_the_panel() {
        ask.fill({ mode: "albums", count: 999, from: { kind: "any" }, prompt: "Like Blackwater Park" })
        compare(ask.mode, "albums")
        compare(ask.count, 24, "a count past the bounds comes back inside them")
        compare(ask.from, "any")
        compare(ask.prompt, "Like Blackwater Park")
    }
}
