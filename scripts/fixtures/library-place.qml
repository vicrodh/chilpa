import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.blacklist
import app.chilpa.folders
import "qrc:/qt/qml/app/chilpa/qml"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The unified library is scrolled, a source's record is played, and the first
// stream measures what the source never said: the library is read again while
// its page is open. The page stays where it was (issue 78), and so it does
// when records come and go over it, with every card drawn as its own record.
ApplicationWindow {
    id: window
    width: 1280; height: 800; visible: true
    property string music: ""
    property var steps: []
    property int at: 0
    property int quiet: 0
    property int revision: 0
    property int expected: 0
    property int rows: 0
    property string view: "grid"
    // The records in their order, as {id, title}: before a change, and what
    // has to be drawn after it. An id of 0 is a record that just arrived.
    property var before: []
    property var wanted: []
    property double record: 0
    property bool playing: Player.playing
    property var failures: []
    ScreenHost { id: host; anchors.fill: parent }
    Connections { target: Library; function onRevChanged() { window.quiet = 0 } }
    function find(item, name) {
        if (!item || item.objectName === name) return item
        for (const child of item.children || []) { const found = find(child, name); if (found) return found }
        return null
    }
    function grid() { return find(host.item, view === "albums" ? "albumsPageGrid" : "libraryAlbums") }
    function offset() { const view = grid().scrollView; return Math.round(view.contentY - view.originY + view.topMargin) }
    function check(ok, what) {
        console.log("SMOKE " + (ok ? "ok " : "FAIL ") + view + ": " + what)
        if (!ok) failures.push(what)
    }
    function stayed(what) {
        check(Library.rev > revision, what + " reads the library again")
        check(Math.abs(offset() - expected) <= 1, what + " keeps the place: " + offset() + " of " + expected)
    }
    function scroll(from) {
        const cards = grid(), view = cards.scrollView
        let card = from
        while (cards.model.albumId(card, 0) > 0) ++card
        record = cards.model.albumId(card, 0)
        Visit.moved(view)
        view.contentY = view.originY - view.topMargin + Math.floor(card / cards.columns) * (cards.rowHeight + view.spacing)
        expected = offset(); revision = Library.rev; rows = view.count
    }
    function look(card) {
        const cards = grid(), view = cards.scrollView
        Visit.moved(view)
        view.contentY = view.originY - view.topMargin + Math.floor(card / cards.columns) * (cards.rowHeight + view.spacing)
        expected = offset(); revision = Library.rev
    }
    function records() {
        const model = grid().model, out = []
        for (let at = 0; at < model.albums; ++at) out.push({id: model.albumId(at, 0), title: model.title(at, 0)})
        return out
    }
    function inserted(into) {
        const out = []
        for (const one of into) {
            out.push(one)
            for (const [after, count] of [[10, 11], [132, 12]])
                if (one.title === "Remote record " + String(after).padStart(3, "0"))
                    for (let at = 0; at < count; ++at) out.push({id: 0, title: "Between " + String(after).padStart(3, "0") + " " + String(at).padStart(2, "0")})
        }
        return out
    }
    // The card or row on the screen for the record at a position, not the model's word for it.
    function drawn(item, at) {
        if (!item.visible) return null
        if (item.albumId !== undefined && item.tint !== undefined) return item.tint === at ? item : null
        for (const child of item.children) { const found = drawn(child, at); if (found) return found }
        return null
    }
    function draws(what) {
        const cards = grid(), view = cards.scrollView, step = cards.rowHeight + view.spacing
        const first = Math.ceil((offset() - 1) / step) * cards.columns
        const last = Math.min(wanted.length, Math.ceil((offset() + view.height) / step) * cards.columns)
        const wrong = []
        for (let at = first; at < last; ++at) {
            const card = drawn(view.contentItem, at), is = wanted[at]
            const title = card ? card.title.replace(" (Remastered)", "") : "nothing"
            if (title !== is.title || is.id !== 0 && card.albumId !== is.id) wrong.push(at + " is " + title + ", not " + is.title)
        }
        check(last > first && wrong.length === 0, what + " draws " + Math.max(0, last - first) + " cards from " + first + (wrong.length ? ", " + wrong.length + " wrong: " + wrong[0] : ""))
    }
    function changed(what) {
        stayed(what)
        draws(what)
        check(grid().model.albums === wanted.length, what + " leaves " + grid().model.albums + " records of " + wanted.length)
        // What is at its end, and that nothing is drawn after it.
        const view = grid().scrollView, place = view.contentY
        view.positionViewAtEnd(); view.forceLayout()
        draws(what + ", at the end,")
        check(!drawn(view.contentItem, wanted.length), what + " leaves no card after the last")
        view.contentY = place; view.forceLayout()
    }
    function atTop(what) { check(Library.rev > revision, what + " reads the library again"); check(offset() === 0, what + " starts at the top: " + offset()) }
    // Records that come and go over the place and inside it, with nothing chosen.
    function changes(name) {
        const middle = window.music + "/middle"
        return [
            [() => { view = name; if (name !== "albums") SettingsModel.libraryView = name; Navigation.go("home", 0) }, 800],
            [() => Navigation.go(name === "albums" ? "albums" : "library", 0), 3500],
            [() => { look(140); before = records(); wanted = inserted(before); LibraryFolders.add(middle) }, 4000],
            [() => { check(wanted.length === before.length + 23, "the records to insert have their place"); changed("records inserted") }, 0],
            [() => { revision = Library.rev; record = records().find(one => one.title.startsWith("Between 010 00")).id; Library.keepAlbumApart(record, true) }, 2500],
            [() => {
                stayed("a record kept apart"); check(grid().model.albums === wanted.length + 1, "it has a card of its own")
                revision = Library.rev; Library.keepAlbumApart(record, false)
            }, 2500],
            [() => changed("a record grouped again"), 0],
            [() => { look(140); wanted = before; LibraryFolders.forget(middle) }, 4000],
            [() => changed("records removed"), 0],
            // One less over a page that is at its end.
            [() => { grid().scrollView.positionViewAtEnd(); record = before[100].id; wanted = before.filter(one => one.id !== record); Blacklist.call("blacklist:block", record) }, 2500],
            [() => {
                draws("a record blocked, from the end,")
                check(grid().model.albums === wanted.length, "it is gone: " + grid().model.albums + " of " + before.length)
                wanted = before; look(140); Blacklist.call("blacklist:unblock", record)
            }, 2500],
            [() => changed("a record unblocked"), 0],
            // How records are grouped is a choice of the listener.
            [() => { look(140); Library.groupAlbums(!Library.groupVersions) }, 2500],
            [() => { atTop("grouping versions"); look(140); Library.groupCopies(!Library.groupSources) }, 2500],
            [() => { atTop("grouping copies"); Library.groupAlbums(!Library.groupVersions); Library.groupCopies(!Library.groupSources) }, 2500]
        ]
    }
    // What each step does, and how long it waits. The hold of a place just
    // restored lasts 2.5 s: what is under test comes after it.
    function scenario(name, from, folder) {
        return [
            [() => { view = name; SettingsModel.libraryView = name; Navigation.go("home", 0) }, 800],
            [() => Navigation.go("library", 0), 3000],
            // Each play is of a record not played yet: only the first one measures.
            // Play on the card, then the record, then Back.
            [() => { scroll(from); AlbumActions.play(record, false) }, 3000],
            [() => { stayed("a play from the card"); grid().open(record, "") }, 1500],
            [() => Navigation.back(), 1500],
            [() => check(Math.abs(offset() - expected) <= 1, "Back after a play from the card keeps the place: " + offset() + " of " + expected), 2000],
            // The record, Play on its page and Back before its stream opens.
            [() => { scroll(from + 40); grid().open(record, "") }, 2000],
            [() => { revision = Library.rev; find(host.item, "albumPlay").clicked() }, 300],
            [() => Navigation.back(), 1500],
            [() => check(Math.abs(offset() - expected) <= 1, "Back returns to the place: " + offset() + " of " + expected), 7000],
            [() => stayed("a stream that opens after Back"), 0],
            // Records that arrive while the page is open.
            [() => { revision = Library.rev; LibraryFolders.add(folder) }, 3500],
            [() => { stayed("a folder added"); check(grid().scrollView.count > rows, "its records are there: " + grid().scrollView.count + " rows over " + rows) }, 0],
            // A choice of the listener is another list, from its top.
            [() => Library.applyQuery("artist:Remote"), 2000],
            [() => { check(offset() === 0, "a choice starts at the top: " + offset()); Library.applyQuery("") }, 1500]
        ]
    }
    Timer {
        interval: 200; repeat: true; running: window.at === 0
        onTriggered: {
            if (++window.quiet < 15 || Library.busy || !Library.summary.startsWith("240 ")) return
            window.steps = scenario("grid", 140, window.music + "/first").concat(changes("grid"),
                scenario("list", 90, window.music + "/second"), changes("list"), changes("albums"))
            window.at = 1; next.start()
        }
    }
    Timer {
        id: next; interval: 0
        onTriggered: {
            const step = window.steps[window.at - 1]
            if (!step) {
                console.log("SMOKE library place completed failures=" + window.failures.length)
                Qt.exit(window.failures.length ? 1 : 0)
                return
            }
            window.at++
            step[0]()
            interval = step[1]; restart()
        }
    }
    Timer { interval: 240000; running: true; onTriggered: { console.log("SMOKE FAIL library place timed out: " + Library.summary); Qt.exit(1) } }
}
