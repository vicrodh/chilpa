import QtQuick
import app.chilpa
import app.chilpa.artwork

// Says when what a discovery page shows may have changed: the library, a
// source or a picture. The labels also follow the source filter.
Item {
    id: freshness
    property string mode: ""
    signal stale()
    Connections {
        target: Library
        function onContentRevChanged() { freshness.stale() }
        function onRemoteRevChanged() { freshness.stale() }
        function onRevChanged() { if (freshness.mode === "labels") freshness.stale() }
        function onExcludedSourcesChanged() { if (freshness.mode === "labels") freshness.stale() }
    }
    Connections { target: Artwork; function onRevChanged() { freshness.stale() } }
}
