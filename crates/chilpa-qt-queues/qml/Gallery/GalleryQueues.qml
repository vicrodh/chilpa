import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

TitledFlow {
    title: "Queues"
    QueueAbout { width: Metrics.listenArt; height: Metrics.listenArt }
    ListenNow { width: Metrics.listenArt; height: Metrics.listenArt * 2 } // derived: the art and room for a tab under it
    ListenStrip { height: Metrics.listenArt * 2 } // derived: the same room, sliding as its button folds it
    QueueFooter { width: Metrics.rightPanel }
    QueueEnds { summary: "12 songs 1 hr 5 min"; remaining: 65 * 60000 } // derived: an hour and five minutes
    Item {
        width: Metrics.rightPanel
        height: Metrics.queueRow * 2 // derived: two queued rows
        ListView { id: sampleQueueList; anchors.fill: parent; model: 0 }
    QueuePanelDrag { anchors.fill: parent; rows: sampleQueueList; model: ({ playingRow: () => -1, moveInPlaylistTo: () => {} }) }
    }
    QueueSignalPath {
        width: Metrics.listenArt
        document: ({status:"unverified",summary:"Path unverified",stages:[
            {label:"Source",value:"FLAC · 24-bit / 96 kHz",detail:"Source metadata"},
            {label:"Processing",value:"Unchanged",detail:"No sample changes reported"},
            {label:"Output",value:"96000 Hz · PCM 24/32 · 2 channels",detail:"No physical readback"},
            {label:"Device",value:"Example DAC",mode:"Mode not reported"}]})
    }
    QueueMergeDialog { document: ({selected: "1", tabs: [{id:"1", name:"First", count:12}, {id:"2", name:"Second", count:8}]}) }
    QueuePanel { width: Metrics.rightPanel; height: Metrics.queueMin }
    ListenBuffers { width: Metrics.settingsMaxWidth; document: ({ selected: "1", tabs: [{id: "1", name: "Jazz", count: 12, playing: true}, {id: "2", name: "Later", count: 8, playing: false}] }) }
    QueueColumns {}
    QueueRailActions { playing: true; filled: true }
}
