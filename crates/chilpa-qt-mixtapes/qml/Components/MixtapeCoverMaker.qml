import QtQuick
import app.chilpa.mixtapes
import app.chilpa.cover.maker

// Where the cover maker meets collections.
QtObject {
    readonly property bool here: true
    // It moves when a cover was made or changed there.
    readonly property int rev: CoverMaker.rev
    // Whether the cover it has was made there, and can be gone back to.
    function editable(mixtapeId) { return CoverMaker.editable("collection", mixtapeId, CoverMaker.rev + Mixtapes.rev) }
    function request(mixtapeId) { CoverMaker.request("collection", mixtapeId) }
}
