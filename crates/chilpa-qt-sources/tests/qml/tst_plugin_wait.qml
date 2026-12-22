import QtQuick
import QtQuick.Window
import QtTest
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Patterns"

// A plugin that waits for a sign-in: its settings are asked for again and
// again, and nothing of it is seen until the answer changes.
TestCase {
    id: test
    name: "PluginWait"
    when: windowShown
    width: 960
    height: 800
    visible: true
    readonly property var plugin: ({id: "account", name: "Account", native: true, settings: true, enabled: true})
    QtObject {
        id: backend
        property var calls: []
        property var state: ({installed: [], busy: false})
        function pluginsJson() { return JSON.stringify(state) }
        // What the host does: a quiet question shows nothing, any other empties the form.
        function pluginCommand(action, input) {
            const asked = JSON.parse(input)
            calls = calls.concat([[action, asked]])
            if (action === "settings" && asked.refresh !== true && state.form)
                state = Object.assign({}, state, {form: null, busy: true, settings_loading_id: asked.id})
        }
    }
    PluginManager { id: manager; width: 900; height: 800; page: backend }
    function doc(phase, more) {
        return Object.assign({revision: 1, status: {phase: phase, label: "Waiting for the browser"},
            wizard: {step: 2, waiting: true, refresh_ms: 5000, description: "Finish signing in.", steps: [{label: "Prepare"}, {label: "Account"}]},
            form: {fields: [], actions: [{key: "cancel", label: "Cancel", fields: []}]}, values: {}}, more || {})
    }
    // The page and how it is waited for, as the host publishes them.
    function show(document, more) {
        backend.state = Object.assign({installed: [plugin], settings_id: plugin.id, busy: false, form: document,
            wait: document.wizard.waiting ? {every: document.wizard.refresh_ms || 5000, over: false} : null}, more || {})
        manager.read()
    }
    function open(document) {
        backend.state = {installed: [plugin], busy: false}
        manager.read(); manager.settings(plugin)
        tryCompare(manager.detailsView, "opened", true)
        show(document)
        backend.calls = []
        waitForRendering(test)
    }
    function part(name) { return findChild(manager, name) || findChild(manager.detailsView.contentItem, name) }
    function timers() { return [part("accountSetupPoll")].filter(timer => timer.running) }
    QtObject {
        id: raised
        property int count: 0
        function requestActivate() { ++count }
    }
    function init() { Motion.reduced = false; raised.count = 0; manager.owner = raised }
    function cleanup() { manager.detailsView.close(); tryCompare(manager.detailsView, "visible", false); Motion.reduced = false }

    function test_thirty_seconds_of_waiting_show_nothing_data() { return [{tag: "running"}, {tag: "waiting"}] }
    function test_thirty_seconds_of_waiting_show_nothing(data) {
        open(doc(data.tag))
        const form = part("pluginSettingsForm"), cancel = part("pluginAction_cancel"), refreshed = Sources.refreshCount
        const said = part("statusMessage").text
        for (let second = 5; second <= 30; second += 5) {
            const running = timers()
            compare(running.length, 1, "one timer asks")
            compare(running[0].interval, 5000)
            running[0].triggered()
            manager.read()
            verify(form.visible && form.enabled, "at " + second + " s")
            verify(cancel.enabled)
            verify(part("pluginAction_cancel") === cancel, "the same button")
            compare(part("statusMessage").text, said)
        }
        compare(backend.calls.length, 6)
        for (const [action, asked] of backend.calls) compare([action, asked.refresh], ["settings", true])
        compare(Sources.refreshCount, refreshed)
    }
    function test_a_plugin_without_a_pace_is_asked_quietly_too() {
        const waiting = doc("running")
        delete waiting.wizard.refresh_ms
        open(waiting)
        const running = timers()
        compare(running.length, 1)
        compare(running[0].objectName, "accountSetupPoll")
        running[0].triggered()
        compare(backend.calls, [["settings", {id: "account", refresh: true}]])
    }
    function test_a_message_that_changes_keeps_the_button_under_the_pointer() {
        open(doc("waiting"))
        const cancel = part("pluginAction_cancel")
        show(doc("waiting", {revision: 2, status: {phase: "waiting", label: "Still waiting"}}))
        compare(part("pluginValidationArea").label, "Still waiting")
        verify(part("pluginAction_cancel") === cancel)
        mouseClick(cancel)
        compare(backend.calls[0][0], "submit")
        compare(backend.calls[0][1].submission.revision, 2)
    }
    function test_a_wait_that_is_over_asks_no_more_and_rests_the_bar() {
        open(doc("waiting"))
        compare(timers().length, 1)
        show(doc("waiting"), {wait: {every: 5000, over: true}})
        compare(timers().length, 0)
        verify(!findChild(part("pluginValidationArea"), "statusSweep").visible)
        show(doc("waiting"))
        compare(timers().length, 1, "the same page, waited for again")
    }
    function test_the_end_is_told_once_and_only_by_the_host() {
        open(doc("waiting"))
        const refreshed = Sources.refreshCount
        const ready = doc("ready", {revision: 2, wizard: {step: 2, waiting: false, steps: [{label: "Prepare"}, {label: "Account"}]}})
        show(ready)
        compare([Sources.refreshCount, raised.count], [refreshed, 0], "another page, ready already, ends nothing")
        show(ready, {settled: {number: 1, front: true}}); manager.read(); manager.read()
        compare([Sources.refreshCount, raised.count], [refreshed + 1, 1])
        show(ready, {settled: {number: 2, front: false}})
        compare([Sources.refreshCount, raised.count], [refreshed + 2, 1])
        compare(timers().length, 0)
    }
    Component { id: fresh; PluginManager { width: 900; height: 800; page: backend; owner: raised } }
    function test_a_new_page_tells_of_no_wait_that_is_past() {
        backend.state = {installed: [plugin], busy: false, settled: {number: 3, front: true}}
        const refreshed = Sources.refreshCount
        const late = createTemporaryObject(fresh, test)
        late.read()
        compare([Sources.refreshCount, raised.count], [refreshed, 0])
        compare(late.settled, 3)
    }
    function test_a_minimized_window_goes_on_asking_with_its_bar_at_rest() {
        open(doc("waiting"))
        const status = part("pluginValidationArea")
        compare(status.moving, true)
        test.Window.window.visibility = Window.Minimized
        tryCompare(status, "moving", false)
        compare(timers().length, 1)
        test.Window.window.visibility = Window.Windowed
        tryCompare(status, "moving", true)
    }
    function test_closing_before_the_host_has_read_the_opening_says_so() {
        backend.state = {installed: [plugin], busy: false}
        manager.read(); manager.settings(plugin)
        tryCompare(manager.detailsView, "opened", true)
        manager.detailsView.close()
        tryCompare(manager.detailsView, "visible", false)
        compare(backend.calls[backend.calls.length - 1][0], "settings_closed")
    }
    function test_closing_while_it_loads_says_so_too() {
        open(doc("waiting"))
        backend.state = Object.assign({}, backend.state, {form: null, wait: null, settings_loading_id: plugin.id})
        manager.read()
        manager.detailsView.close()
        tryCompare(manager.detailsView, "visible", false)
        compare(backend.calls.map(call => call[0]), ["settings_closed"])
    }
    function test_closing_says_so() {
        open(doc("waiting"))
        manager.detailsView.close()
        tryCompare(manager.detailsView, "visible", false)
        compare(backend.calls.map(call => call[0]), ["settings_closed"])
    }
    function test_waiting_wears_the_color_of_running_and_the_bar_sweeps() {
        open(doc("waiting"))
        const status = part("pluginValidationArea"), sweep = findChild(part("pluginValidationArea"), "statusSweep")
        compare(status.labelColor, Theme.color.statusWarning)
        const height = status.height
        verify(sweep && sweep.visible)
        show(doc("waiting", {progress: {done: 1, total: 4}}))
        verify(!sweep.visible)
        verify(findChild(part("pluginValidationArea"), "statusProgress").visible)
        compare(status.height, height)
    }
}
