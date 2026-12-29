import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Context menu for compositions and recordings in DiscoveryWorkTable.
MenuCascade {
    id: menu
    property string selectionKey: ""
    property string entryLabel: ""
    property var excludedSources: []
    signal openRequested(var entry)
    signal queueRequested(string key, string action, string label)

    function roleEntry(label, act, names) {
        const list = names && names.length ? Array.from(names) : []
        if (list.length === 0) return null
        if (list.length === 1) return {text: label, act: act, name: list[0]}
        return {text: label, submenu: true, children: list.map(name => ({text: name, act: act, name: name}))}
    }

    function show(entry, recordings, workSelection, left, top) {
        if (!entry || !entry.kind) return
        const base = workSelection && workSelection.kind === "work" ? workSelection
            : {kind: "work", name: entry.workTitle || entry.name || "", work: entry.work || "", composers: entry.composers || []}
        const target = recordings || entry.kind === "recording"
            ? Object.assign({}, base, {recording: entry.recording || "", recordingTitle: entry.name || "", performer: entry.artist || "", album: entry.album || 0})
            : {kind: "work", name: entry.name || "", work: entry.work || "", composers: entry.composers || []}
        // Under an album, a work is that album's recording of it.
        if (target.kind === "work" && !target.recording && entry.recording) Object.assign(target, {recording: entry.recording, recordingTitle: entry.recordingTitle || "", album: entry.album || 0})
        if (!target.recording && excludedSources.length > 0) target.excluded_sources = excludedSources
        selectionKey = JSON.stringify(target)
        entryLabel = entry.name || ""
        title = entryLabel
        const items = [
            {text: I18n.tr("Play now", I18n.rev), act: "play", glyph: Icons.playerPlayFilled, filled: true},
            {text: I18n.tr("Shuffle", I18n.rev), act: "shuffle", glyph: Icons.arrowsShuffle},
            {text: I18n.tr("Play next", I18n.rev), act: "next", glyph: Lucide.listStart, family: Lucide.font},
            {text: I18n.tr("Add to queue", I18n.rev), act: "queue", glyph: Lucide.listEnd, family: Lucide.font},
            {text: I18n.tr("Play later", I18n.rev), act: "later", glyph: Lucide.listPlus, family: Lucide.font}
        ]
        const navigation = []
        if ((entry.album || 0) !== 0) navigation.push({text: I18n.tr("Open album", I18n.rev), act: "album", album: entry.album})
        const composers = entry.composers && entry.composers.length > 0
            ? entry.composers
            : (workSelection && workSelection.composers && workSelection.composers.length > 0 ? workSelection.composers : [])
        const composerItem = roleEntry(I18n.tr("Go to composer", I18n.rev), "composer", composers)
        if (composerItem) navigation.push(composerItem)
        const conductorItem = roleEntry(I18n.tr("Go to conductor", I18n.rev), "conductor", entry.conductors || [])
        if (conductorItem) navigation.push(conductorItem)
        const ensembleItem = roleEntry(I18n.tr("Go to ensemble", I18n.rev), "ensemble", entry.ensembles || [])
        if (ensembleItem) navigation.push(ensembleItem)
        entries = navigation.length > 0 ? items.concat([{separator: true}], navigation) : items
        x = left
        y = top
        open()
    }

    onActionChosen: chosen => {
        const action = chosen.act || ""
        if (action === "album") { Navigation.go("album", chosen.album); return }
        if (action === "composer" || action === "conductor" || action === "ensemble") {
            openRequested({kind: action, name: chosen.name})
            return
        }
        if (action === "play" || action === "shuffle" || action === "next" || action === "queue" || action === "later") {
            queueRequested(selectionKey, action, entryLabel)
        }
    }
}
