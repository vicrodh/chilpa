import QtQuick
import app.chilpa
import app.chilpa.details
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/details/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The right panel (design/02 5, frontend ADR-0011): the queue, the lyrics
// and the details of a record share one card. Dividers split them anywhere
// between their minimums, and each share is remembered; what does not fit
// folds to its title (`PanelPlan`).
Rectangle {
    id: card

    property Component mediaContent
    property bool queueShown: SettingsModel.queueOpen
    property bool lyricsShown: SettingsModel.lyricsOpen
    property bool detailsShown: Details.open
    readonly property var source: JSON.parse(Sources.snapshot || "{}")
    readonly property bool spoken: !!source.playing_entry && ["radio", "podcasts"].indexOf(source.medium) >= 0

    // The lyrics' place is a station's or an episode's while one plays.
    readonly property string words: !spoken ? I18n.tr("Lyrics", I18n.rev) : source.playing_entry.live ? I18n.tr("On air", I18n.rev) : I18n.tr("Episode notes", I18n.rev)

    function close(name) {
        if (name === "queue") SettingsModel.queueOpen = false
        else if (name === "lyrics") SettingsModel.lyricsOpen = false
        else Details.open = false
    }

    radius: Metrics.radiusPanel
    // Half alpha over the dynamic background, so the field shows through.
    color: Theme.ambient ? Theme.color.ambientSidebar : Theme.color.surfaceSidebar

    Edge {}

    PanelPlan {
        id: plan
        height: card.height
        queue: card.queueShown
        lyrics: card.lyricsShown
        details: card.detailsShown
        front: Details.front
        pair: SettingsModel.queueShare
        beside: Details.beside
        first: Details.first
        second: Details.second
        onShared: (name, value) => { if (name === "pair") SettingsModel.queueShare = value; else Details.share(name, value) }
    }

    Loader {
        id: queue
        objectName: "rightPanelQueue"
        visible: card.queueShown && !plan.at.queue.folded
        width: parent.width
        height: plan.at.queue.height
        source: "qrc:/qt/qml/app/chilpa/queues/qml/Patterns/QueuePanel.qml"
        Connections { target: queue.item; function onClosed() { card.close("queue") } }
    }

    Loader {
        active: visible
        visible: lyrics.wanted && card.spoken
        sourceComponent: card.mediaContent
        y: lyrics.y; width: parent.width; height: lyrics.height
    }

    LyricsPanel {
        id: lyrics
        objectName: "rightPanelLyrics"
        readonly property bool wanted: card.lyricsShown && !plan.at.lyrics.folded
        visible: wanted && !card.spoken
        y: plan.at.lyrics.y
        width: parent.width
        height: plan.at.lyrics.height
        onClosed: card.close("lyrics")
    }

    // Closed or folded there is no panel, and nothing follows the page.
    Loader {
        id: details
        objectName: "rightPanelDetails"
        active: visible
        visible: card.detailsShown && !plan.at.details.folded
        y: plan.at.details.y
        width: parent.width
        height: plan.at.details.height
        source: "qrc:/qt/qml/app/chilpa/details/qml/Patterns/DetailsPanel.qml"
        Binding { target: details.item; property: "playing"; value: card.spoken ? 0 : Player.albumId; when: details.item !== null }
        Connections { target: details.item; function onClosed() { card.close("details") } }
    }

    Repeater {
        model: plan.names
        FoldedPanel {
            required property string modelData
            objectName: "folded_" + modelData
            visible: plan.at[modelData].folded
            y: plan.at[modelData].y
            width: card.width
            title: modelData === "queue" ? I18n.tr("Queue", I18n.rev) : modelData === "lyrics" ? card.words : I18n.tr("Details", I18n.rev)
            onClicked: Details.front = modelData
            onClosed: card.close(modelData)
        }
    }

    Repeater {
        model: ["queue", "lyrics"]
        ResizeHandle {
            required property string modelData
            objectName: "seam_" + modelData
            visible: plan.at[modelData].seam
            vertical: false
            width: card.width
            y: plan.at[modelData].y + plan.at[modelData].height - height / 2 // derived: centered on the seam
            onStarted: plan.grab(modelData)
            onMoved: (delta) => plan.drag(delta)
            onReleased: plan.drop()
            onCanceled: plan.cancel()
        }
    }
}
