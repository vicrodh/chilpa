import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import "../../qml/Components"

// The rail files an artist where the library's A-Z bar does: by its name
// without a leading article and without its accent, spaces around it left out.
TestCase {
    name: "ScenePanelRail"; when: windowShown; visible: true; width: 320; height: 600
    Component { id: maker; ScenePanelRail { width: 320; height: 600 } }

    function test_artists_file_under_their_letter() {
        const rail = createTemporaryObject(maker, this, {artists: [
            {mbid:"1", title:"Ñandú"},
            {mbid:"2", title:"Ángel"},
            {mbid:"3", title:"The Beatles"},
            {mbid:"4", title:"  Zoé"},
            {mbid:"5", title:"Bob Dylan"},
            {mbid:"6", title:"50 Cent"}
        ]})
        const filed = []
        let heading = ""
        for (const entry of rail.entries) {
            if (entry.heading)
                heading = entry.heading
            else
                filed.push(heading + " " + entry.artist.title)
        }
        compare(filed, ["# 50 Cent", "A Ángel", "B The Beatles", "B Bob Dylan", "N Ñandú", "Z   Zoé"])
    }
}
