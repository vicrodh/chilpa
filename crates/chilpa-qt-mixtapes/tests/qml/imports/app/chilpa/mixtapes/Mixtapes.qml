pragma Singleton
import QtQuick

// The collections' bridge for the tests: it keeps what it was asked, in
// order, and answers from what a test sets. There are none unless a test
// says so.
QtObject {
    property int rev: 0
    property double shown: 0
    property bool loading: false
    property string page: ""
    property string undo: ""
    property bool exporting: false

    property var noted: []
    property var lists: []
    // What the next write or read answers with, when it goes wrong.
    property string failure: ""
    property var answer: ({})
    property string unread: ""
    property int made: 9
    property int visits: 0
    // How many times the list was read. Counted aside: a reading is part of a
    // binding, which would follow it.
    readonly property var tally: ({ catalog: 0 })

    signal asking(int request)
    signal asked(int request, string items, string shown)
    signal exported(string result)
    signal editAsked(double id)
    signal describeAsked(double id)
    signal deleteAsked(double id, string name)
    signal itemOpened(string screen, double id, string key)
    signal mixReady(string answer)
    signal refused(string reason)
    signal removed(double id)

    function note(what) { noted = noted.concat([what]) }
    function mixtape(id, name, more) {
        const count = more?.count ?? 1
        return Object.assign({ id: id, name: name, description: "", cover: "", covers: [], count: count, counted: count + (count === 1 ? " item" : " items"),
            visible: true, play_count: 0, last_played_at: null, created_at: 1800000000, updated_at: 1800000000 + id }, more || {})
    }
    function keep(next) { lists = next; rev++ }
    function reset() { lists = []; places = ({}); awaited = []; noted = []; failure = ""; answer = ({}); unread = ""; page = ""; shown = 0; undo = ""; exporting = false; rev++; tally.catalog = 0; tally.held = "" }

    // `tally.held` is `unread` that nobody hears change, as the library's.
    function catalog(at) { tally.catalog++; return JSON.stringify(unread || tally.held ? { collections: [], error: unread || tally.held } : { collections: lists, error: "" }) }
    function open(id) { note("open:" + id); shown = id; page = ""; return ++visits }
    function leave(visit) { note("leave:" + visit) }
    function use(id, itemsJson, action) { note(action + ":" + id + ":" + itemsJson) }
    function write(command) {
        const said = JSON.parse(command)
        note(command)
        if (failure) return JSON.stringify({ id: 0, added: 0, already: 0, left_out: 0, removed: [], error: failure })
        if (said.do === "create") keep(lists.concat([mixtape(made, said.name, { count: 0 })]))
        else if (said.do === "edit") keep(lists.map(one => one.id === said.id ? Object.assign({}, one, { name: said.name, description: said.description }) : one))
        else if (said.do === "visible") keep(lists.map(one => one.id === said.id ? Object.assign({}, one, { visible: said.visible }) : one))
        else if (said.do === "delete") { keep(lists.filter(one => one.id !== said.id)); removed(said.id) }
        else rev++
        return JSON.stringify(Object.assign({ id: said.do === "create" ? made : said.id, added: 0, already: 0, left_out: 0, removed: [], error: "" }, answer))
    }
    function change(command) { const said = JSON.parse(write(command)); if (said.error) refused(said.error) }
    function movedOn() { undo = "" }
    function openItem(item) { note("item:" + item) }
    // Where each item is, by its id, as `place` answers it.
    property var places: ({})
    function place(item) { return JSON.stringify(places[item] || { screen: "", id: 0, key: "", error: "" }) }
    // The records whose sources are being asked for their tracks.
    property var awaited: []
    function reads(record) { return awaited.includes(record) }
    function renew() { note("renew"); rev++ }
    // The answer to the last one asked is the test's to give, as `offered`
    // tells it, or late.
    property int requests: 0
    function ask(kind, idsJson) { note("ask:" + kind + ":" + idsJson); asking(++requests) }
    function offer(found) { note("offer:" + found); asking(++requests) }
    function offered(more) { return JSON.stringify(Object.assign({ title: "", artist: "", count: 1, left_out: 0, collections: lists, error: "" }, more || {})) }
    function mix(id) { note("mix:" + id) }
    function playMix(ticket, size) { note("playMix:" + ticket + ":" + size); return size }
    function dropMix(ticket) { note("dropMix:" + ticket) }
    function exportTo(id, plain) { note("export:" + id + ":" + plain) }
    function cancelExport() { note("cancelExport"); exporting = false }
    function chooseCover(id) { note("cover:" + id) }
}
