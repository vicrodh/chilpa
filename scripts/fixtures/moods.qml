import QtQuick
import app.chilpa
import app.chilpa.folders
import app.chilpa.kit
import app.chilpa.sonic
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Moods in the real window, from off to a first mood that plays: it presses
// what a listener would and says when each thing happened. Told to, it also
// saves how each state looks.
Item {
    id: smoke
    property string music: ""
    property string shots: ""
    property int tracks: 0
    // Stops at the first mix, or goes on to the pages once all is heard.
    property bool toTheEnd: false
    property var sizes: [[1280, 800]]

    property var window: null
    property double began: 0
    property string face: ""
    property var said: ({})
    property string doing: "opening"
    property int saving: 0
    property string first: ""
    property var tour: []
    readonly property var doc: JSON.parse(Moods.face || "{}")

    function note(what) {
        if (said[what]) return
        said[what] = true
        console.log("SMOKE " + ((Date.now() - began) / 1000).toFixed(1) + " " + what)
    }
    function end(what) { console.log("SMOKE " + what); if (window) Player.quit(); else Qt.exit(1) }
    // The states that end by themselves are kept at one size.
    function shoot(name) {
        if (shots === "" || said["shot " + name]) return
        said["shot " + name] = true
        ++saving
        window.contentItem.grabToImage(result => { result.saveToFile(shots + "/" + name + ".png"); --saving })
    }

    Component.onCompleted: {
        began = Date.now()
        const component = Qt.createComponent("qrc:/qt/qml/app/chilpa/qml/Main.qml")
        if (component.status !== Component.Ready) return end("FAIL " + component.errorString())
        window = component.createObject(null)
        window.width = sizes[0][0]; window.height = sizes[0][1]
        // A grab leaves out the window's own colour.
        backdrop.createObject(window.contentItem)
        Moods.watch(true)
        LibraryFolders.rescan(music)
    }

    Component { id: backdrop; Rectangle { anchors.fill: parent; z: -1; color: Theme.color.surfaceWindow } }

    // One page after another, each at every size.
    function walk() {
        const stops = [["moods", 0, "", "finished"], ["mood", 0, first, "mood"], ["mood", seed(), "", "like"], ["settings", 0, "moods", "settings"],
            ["moods", 0, "", "opened"], ["settings", 0, "plugins", "held"], ["settings", 0, "moods", "settings-off"]]
        for (const [screen, id, key, name] of stops) for (const size of sizes) tour.push({screen, id, key, size, name: name + "-" + size[0]})
        doing = "walking"
    }
    function seed() { return JSON.parse(seeds)[0]?.id || 0 }
    property string seeds: "[]"
    Connections {
        target: Moods
        function onArrived(visit, moods, seeds) { smoke.cards(JSON.parse(moods)); smoke.seeds = seeds }
        function onFilled(visit, moods, seeds) { smoke.cards(JSON.parse(moods)); if (JSON.parse(seeds).length) smoke.seeds = seeds }
    }
    function cards(moods) {
        const ready = moods.find(mood => mood.enough)
        if (!ready || first !== "") return
        first = ready.key
        note("first mood " + ready.key + " tracks=" + ready.tracks + " heard=" + doc.tracks.done)
        if (doing === "hearing") Moods.play(0, first)
    }

    Timer {
        interval: 50; repeat: true; running: smoke.window !== null
        onTriggered: smoke.look()
    }
    property int still: 0
    function look() {
        if (saving > 0) return
        const now = doc.face || ""
        if (now !== face) { face = now; still = 0; note("face " + now) } else ++still
        if (doc.tracks && doc.tracks.done > 0 && doing === "hearing") note("first track heard")
        if (doing === "hearing" && first !== "" && Player.path !== "" && Player.playing) note("first mix playing")
        if (doing === "opening") {
            if (!doc.tracks || doc.tracks.total < tracks || LibraryFolders.scanning) return
            Navigation.go("moods", 0)
            // A profile that has heard everything only shows its pages.
            doing = doc.on ? "ready" : "off"; still = 0
        } else if (doing === "ready" && face === "finished" && first !== "" && still > 20) {
            walk()
        } else if (doing === "off" && still > 20) {
            shoot("off")
            began = Date.now()
            Moods.act("ask")
            doing = "asking"
        } else if (doing === "asking" && face === "confirming" && still > 20) {
            shoot("confirming")
            if (saving > 0) return
            const asks = JSON.parse(Moods.question)
            began = Date.now()
            note("accepted size=" + asks.size)
            Moods.accept(asks.revision)
            doing = "hearing"
        } else if (doing === "asking" && face !== "confirming" && face !== "off") {
            // It was allowed before: nothing is asked again.
            note("back on")
            doing = "hearing"
        } else if (doing === "hearing") {
            if (["stopped", "unavailable", "missing", "offline"].includes(face)) { shoot(face); return end("FAIL " + Moods.face) }
            if (still === 6) shoot(face)
            if (first !== "" && said["first mix playing"]) {
                shoot("first-mix")
                if (!toTheEnd) { if (saving === 0) end("moods completed"); return }
                if (face === "finished" && still > 20) walk()
            } else if (face === "finished" && still > 100) end("FAIL no mood has enough tracks " + Moods.face)
        } else if (doing === "walking") {
            if (tour.length === 0) return end("moods completed")
            const stop = tour[0]
            if (!stop.there) {
                stop.there = true; still = 0
                if (stop.name.startsWith("held")) Moods.act("off")
                window.width = stop.size[0]; window.height = stop.size[1]
                if (stop.key !== "") Navigation.goKey(stop.screen, stop.key); else Navigation.go(stop.screen, stop.id)
            } else if (still > 24) { shoot(stop.name); tour.shift() }
        }
    }
    Timer { interval: 1500000; running: true; onTriggered: smoke.end("FAIL it took too long at " + smoke.doing + " " + Moods.face) }
}
