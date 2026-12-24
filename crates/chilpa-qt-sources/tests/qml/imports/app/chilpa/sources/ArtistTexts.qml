pragma Singleton
import QtQuick
QtObject {
    property int rev: 0
    property string search: ""
    property string found: ""
    property string address: ""
    property var texts: ({})
    property bool refuses: false
    property var looked: []
    function kept(name, rev) { return texts[name] || "" }
    function keep(name, text, source, url) { if (refuses) return false; const next = Object.assign({}, texts); next[name] = JSON.stringify({text, source, url}); texts = next; rev++; return true }
    function forget(name) { const next = Object.assign({}, texts); delete next[name]; texts = next; rev++; return true }
    function look(name) { looked = looked.concat([name]); search = "looking" }
    function cancel() { search = ""; found = ""; address = "" }
}
