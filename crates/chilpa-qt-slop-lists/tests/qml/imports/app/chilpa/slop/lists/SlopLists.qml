pragma Singleton
import QtQuick

// The AI Lists bridge as the tests see it: a document the test sets, and
// every command and play it was asked for.
QtObject {
    property string snapshot: JSON.stringify(document)
    property var document: ({ installed: true, plugin: "com.test.slop", name: "AI Lists", folder: "AI Lists", pending: false, error: "",
        options: { connected: true, provider: "anthropic", provider_name: "Anthropic", model: "claude-opus-5-5", local: false,
            modes: { playlist: [10, 200], songs: [5, 30], albums: [3, 24] }, recent: [] },
        sources: [{ id: "com.test.cloud", name: "Cloud" }], folders: [], state: { phase: "idle" } })
    property var asked: []
    property var played: []
    // A plain profile has no AI Lists plugin: the sidebars of other
    // screens' tests keep their usual rows.
    property bool on: false
    function show(doc) { document = doc }
    property int refreshed: 0
    function refresh() { refreshed += 1 }
    function command(action, payload) { asked.push({ action: action, payload: JSON.parse(payload) }) }
    function available() { return on }
    function play(queueOnly) { played.push(queueOnly); return true }
}
