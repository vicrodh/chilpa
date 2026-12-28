import QtQuick
import QtTest
import app.chilpa.kit
import app.chilpa.sonic
import "../../qml/Patterns"

// The one question: everything the plugin asks for, how much comes down, and
// no way out but Turn on that says yes.
TestCase {
    id: test
    name: "MoodsConsent"
    when: windowShown
    visible: true
    width: 700
    height: 700

    MoodsConsentHost { id: host }

    readonly property var asks: ({ revision: 7, permissions: [
        { kind: "storage", domains: [], says: "Keep files" }, { kind: "network", domains: ["models.example.org"], says: "Connect to models.example.org" },
        { kind: "other", domains: [], says: "Read the files of your library" }],
        runtime: "process", account: null, notice: "", size: "64 MB", package_bytes: 43000000, models_bytes: 21000000, replaces: null, changed: false, infinite: true })

    function init() { Moods.reset() }
    function cleanup() { Moods.question = ""; if (host.item) tryCompare(host.item, "opened", false) }
    function put(more) {
        Moods.question = JSON.stringify(Object.assign({}, asks, more || {}))
        tryCompare(host.item, "opened", true)
        waitForRendering(host.item.contentItem)
        return host.item.contentItem
    }
    function texts(body) {
        const found = []
        const look = item => { for (const child of item.children) { if (child.objectName === "consentPermission") found.push(child.text); look(child) } }
        look(body)
        return found
    }

    function test_it_names_all_it_asks_for_and_its_size() {
        const body = put()
        compare(texts(body), ["Keep its own files on this computer", "Download its models from models.example.org", "Read the files of your library"])
        verify(findChild(body, "consentDownload").text.includes("64 MB"))
        verify(findChild(body, "consentInfinite").visible)
        verify(!findChild(body, "consentChanged").visible && !findChild(body, "consentReplaces").visible)
    }

    function test_what_is_not_usual_is_said_too() {
        const body = put({ changed: true, replaces: "0.1.3", notice: "From the plugin", account: "example.org", infinite: false, models_bytes: null })
        verify(findChild(body, "consentChanged").visible)
        verify(findChild(body, "consentReplaces").text.includes("0.1.3"))
        compare(findChild(body, "consentNotice").text, "From the plugin")
        verify(texts(body)[3].includes("example.org"))
        verify(!findChild(body, "consentInfinite").visible)
        verify(findChild(body, "consentDownload").text.includes("and its models"))
        Moods.question = ""
        const bare = put({ size: "", models_bytes: null })
        verify(findChild(bare, "consentDownload").text.includes("does not say how large"))
    }

    function test_only_turn_on_says_yes() {
        let body = put()
        mouseClick(findChild(body, "consentAccept"))
        tryCompare(host.item, "opened", false)
        compare(Moods.asked, ["accept:7"])
        Moods.question = ""
        Moods.asked = []
        body = put()
        verify(findChild(body, "consentDecline").activeFocus, "Enter by accident says no")
        keyClick(Qt.Key_Escape)
        tryCompare(host.item, "opened", false)
        compare(Moods.asked, ["decline:7"])
    }

    function test_a_question_that_goes_away_is_not_answered() {
        put()
        Moods.question = ""
        tryCompare(host.item, "opened", false)
        compare(Moods.asked, [])
    }

    function test_it_fits_a_narrow_window() {
        const shown = test.Window.window, before = shown.width
        shown.width = 360
        tryCompare(shown, "width", 360)
        const body = put({ notice: "A longer notice of the plugin that has to wrap in a narrow window without being cut" })
        verify(host.item.width <= 360)
        for (const name of ["consentAccept", "consentDecline"]) {
            const button = findChild(body, name), at = button.mapToItem(body, 0, 0)
            verify(at.x >= 0 && at.x + button.width <= body.width, name)
        }
        shown.width = before
    }
}
