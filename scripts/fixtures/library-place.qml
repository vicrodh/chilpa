import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.folders
import "qrc:/qt/qml/app/chilpa/qml"

// The unified library is scrolled, a source's record is played, and the first
// stream measures what the source never said: the library is read again while
// its page is open. The page stays where it was (issue 78).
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
    function grid() { return find(host.item, "libraryAlbums") }
    function offset() { const view = grid().scrollView; return Math.round(view.contentY - view.originY + view.topMargin) }
    function check(ok, what) {
        console.log("SMOKE " + (ok ? "ok " : "FAIL ") + SettingsModel.libraryView + ": " + what)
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
        view.contentY = view.originY - view.topMargin + Math.floor(card / cards.columns) * (cards.rowHeight + view.spacing)
        expected = offset(); revision = Library.rev; rows = view.count
    }
    // What each step does, and how long it waits. The hold of a place just
    // restored lasts 2.5 s: what is under test comes after it.
    function scenario(view, from, folder) {
        return [
            [() => { SettingsModel.libraryView = view; Navigation.go("home", 0) }, 800],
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
            window.steps = scenario("grid", 140, window.music + "/first").concat(scenario("list", 90, window.music + "/second"))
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
    Timer { interval: 100000; running: true; onTriggered: { console.log("SMOKE FAIL library place timed out: " + Library.summary); Qt.exit(1) } }
}
