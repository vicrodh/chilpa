import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import "../../qml/Components"

// A request that made no list: each failure says what happened, and a
// refusal offers what the model suggested instead.
TestCase {
    id: test
    name: "StatesCard"
    when: windowShown
    visible: true
    width: 800
    height: 400
    property string suggested: ""
    StatesCard { id: card; width: 760; provider: "Anthropic"; onSuggest: text => test.suggested = text }

    function test_every_failure_has_its_own_words() {
        const seen = {}
        for (const kind of ["key", "limit", "credit", "network", "offline", "answer", "local_unreachable", "library", "provider"]) {
            card.job = { phase: "error", run: { prompt: "x" }, error: { kind: kind, retry_after_s: 40, status: 500 } }
            const title = findChild(card, "slopStateTitle").text
            verify(title !== "", kind)
            verify(seen[title] === undefined, kind + " repeats " + seen[title])
            seen[title] = kind
        }
        card.job = { phase: "error", error: { kind: "limit", retry_after_s: 1 } }
        verify(findChild(card, "slopStateTitle").text.indexOf("1 second.") > 0, "one second, not one seconds")
        card.job = { phase: "error", error: { kind: "limit", retry_after_s: 40 } }
        verify(findChild(card, "slopStateTitle").text.indexOf("40 seconds") > 0)
        verify(findChild(card, "slopRetry").visible)
        card.job = { phase: "error", error: { kind: "key" } }
        verify(findChild(card, "slopStateTitle").text.indexOf("Anthropic") === 0)
        verify(findChild(card, "slopConnect").visible)
        verify(!findChild(card, "slopRetry").visible, "a bad key is not tried again")
    }
    function test_a_refusal_shows_its_suggestion() {
        card.job = { phase: "refused", run: { prompt: "Write me an essay" }, refusal: { suggestion: "20 live songs" } }
        const chip = findChild(card, "slopSuggestion")
        compare(chip.text, "20 live songs")
        chip.clicked()
        compare(suggested, "20 live songs")
        verify(!findChild(card, "slopRetry").visible, "a refusal is not tried again as it was")
    }
}
