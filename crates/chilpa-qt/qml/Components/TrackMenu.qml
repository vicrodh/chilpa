import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Components" as Confirmations
import app.chilpa
import app.chilpa.controls
import app.chilpa.devices
import app.chilpa.sources
import app.chilpa.kit
import app.chilpa.offline
import app.chilpa.tags
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// Context rules come from the facade; QML only decorates and dispatches.
CascadingMenu {
    id: menu
    property TrackListModel model
    property int row: -1
    // What the list's screen adds for one track, { text, glyph }.
    property var rowAction: null
    signal rowActed(int row)
    // The row is a position: once rows move under an open menu it names another track.
    Connections { target: menu.model; function onModelReset() { menu.close() } function onRowsInserted() { menu.close() } function onRowsRemoved() { menu.close() } function onRowsMoved() { menu.close() } }

    function show(at, left, top) {
        row = at
        const icons = {
            play: Icons.playerPlayFilled, queue: Lucide.listEnd,
            next: Lucide.listStart, later: Lucide.listPlus,
            pick: Icons.playlistAdd, album: Icons.disc, artist: SourceGlyphs.musicArtist,
            folder: Icons.folder, sync: Icons.deviceMobile,
            remove: Icons.trash, dequeue: Icons.trash, server_delete: Icons.trash,
            up: Icons.chevronUp, down: Icons.chevronDown, info: Icons.infoCircle
        }
        entries = JSON.parse(model.menuJson(row)).map(function(entry) {
            entry.glyph = icons[(entry.act || "").split(":")[0]] || ""
            if (["queue", "next", "later"].includes(entry.act)) entry.family = Lucide.font
            if ((entry.act || "").split(":")[0] === "artist") entry.family = SourceGlyphs.font
            entry.filled = entry.act === "play"
            return entry
        })
        // Tags, one submenu after "Add to playlist" (the facade's, as Offline's rows are).
        const tagged = JSON.parse(Tags.menu("tracks", model.chosenTrackIdsJson(row)))
        if (tagged.length > 0) { tagged[0].glyph = Icons.tag; const at = entries.findIndex(e => e.act === "pick") + 1; entries = entries.slice(0, at).concat(tagged, entries.slice(at)) }
        const picked = Prefs.collectionsOn ? entries.findIndex(entry => entry.act === "pick") : -1
        if (picked >= 0) entries = entries.slice(0, picked + 1).concat([{ text: I18n.tr("Add to collection…", I18n.rev), act: "collect", glyph: Icons.stack2 }], entries.slice(picked + 1))
        // Offline happens here, in place: the rows show how it goes.
        const offline = JSON.parse(Offline.menu("tracks", model.chosenTrackIdsJson(row)))
        if (offline.length > 0) entries = entries.concat(entries.length > 0 ? [{separator:true}] : [], offline)
        if (rowAction && JSON.parse(model.chosenTrackIdsJson(row)).length === 1)
            entries = entries.concat([{ separator: true }, { act: "row", text: rowAction.text, glyph: rowAction.glyph }])
        if (entries.length === 0) return
        x = left
        y = top
        open()
    }
    onActionChosen: (entry) => {
        const act = entry.act
        if (act.startsWith("offline:")) {
            Offline.call(act.split(":")[1], "tracks", model.chosenTrackIdsJson(row))
            return
        }
        if (act.startsWith("tags:")) {
            Tags.call(act, "tracks", model.chosenTrackIdsJson(row))
            if (entry.keepOpen) refreshBranch(JSON.parse(Tags.menu("tracks", model.chosenTrackIdsJson(row)))[0]?.children || [])
            return
        }
        if (act === "row") {
            rowActed(row)
            return
        }
        if (act === "remove") {
            removal.show(model,row)
            return
        }
        if (act.startsWith("buffer:") || act.startsWith("listen:")) {
            model.listAction(act.startsWith("listen:") ? act.slice("listen:".length) : act, row, -1)
            ListenList.refresh()
            if (act === "buffer:new") Navigation.go("listenlist", 0)
        } else if (act === "play")
            model.playChosen(row)
        else if (act === "next")
            model.playNext(row)
        else if (act === "later")
            model.playLater(row, "")
        else if (act === "queue")
            model.queue(row)
        else if (act === "pick") {
            picker.trackIdsJson = model.chosenTrackIdsJson(row)
            picker.show(x, y)
        } else if (act === "collect")
            Mixtapes.ask("tracks", model.chosenTrackIdsJson(row))
        else if (act === "sync") {
            DeviceSync.useTracks(model.chosenTrackIdsJson(row))
            Navigation.go("deviceSync", 0)
        } else if (act === "dequeue")
            Player.removeQueued(row)
        else if (act === "server_delete") {
            const ids = JSON.parse(model.chosenTrackIdsJson(row))
            if (ids.length === 1) Sources.serverMediaRequested("track", ids[0])
        } else if (act === "info")
            NowAbout.trackInfoRequested(entry.path, entry.title)
        else if (act === "up" || act === "down")
            model.moveInPlaylist(row, act === "up" ? -1 : 1)
        else
            model.go(row, act)
    }
    PlaylistPicker { id: picker; parent: menu.parent }
    Confirmations.ModelActionConfirmation { id: removal }
}
