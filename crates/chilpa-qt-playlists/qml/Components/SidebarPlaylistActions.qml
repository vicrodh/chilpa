import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import app.chilpa.playlists
import app.chilpa.smart.lists
import app.chilpa.offline
import app.chilpa.devices
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

Item {
    id: actions
    property var sidebar
    property var selected: ({})
    signal createPlaylist()
    // An order of the list: the one in use carries the caret of its
    // direction and choosing it again turns it around, as a SortButton
    // does. `own` is true for an order that comes most first, null for one
    // with no direction.
    function order(value, text, own) {
        const on = actions.sidebar.order === value
        if (!on || own === null) return {text: text, action: "sort", value: value, checked: on}
        const down = own === actions.sidebar.ascending
        return {text: text, action: "sort", value: value, glyph: down ? Icons.chevronDown : Icons.chevronUp, accent: true}
    }
    function head(left, top) {
        // The importer is a plugin: with none running, its screen could do nothing.
        const importing = PlaylistImport.available() ? [{text: I18n.tr("Import playlist", I18n.rev), action: "import", glyph: Lucide.importGlyph, family: Lucide.font}] : []
        menu.entries = [
            {text: I18n.tr("New playlist", I18n.rev), action: "create", glyph: Icons.plus},
            {text: I18n.tr("New smart playlist", I18n.rev), action: "createSmart", glyph: Icons.adjustmentsHorizontal},
            {text: I18n.tr("New folder", I18n.rev), action: "folder", glyph: Icons.folderPlus}].concat(importing, [
            {separator: true},
            {text: I18n.tr("Group playlists by source", I18n.rev), action: "group", checked: actions.sidebar.grouped},
            {text: I18n.tr("Show folders", I18n.rev), action: "folders", checked: actions.sidebar.folders},
            {separator: true},
            order("name", I18n.tr("Name", I18n.rev), false),
            order("recent", I18n.tr("Recent", I18n.rev), true),
            order("tracks", I18n.tr("Number of tracks", I18n.rev), true),
            order("custom", I18n.tr("Custom", I18n.rev), null),
            {separator: true},
            {text: I18n.tr("Refresh", I18n.rev), action: "refresh", glyph: Icons.refresh},
            {text: I18n.tr("Manage playlists", I18n.rev), action: "manage", glyph: Lucide.libraryBig, family: Lucide.font}])
        menu.x = left; menu.y = top; menu.open() }
    function row(value, left, top) {
        selected = value
        const folder = value.rowKind === 1
        if (folder && value.nativeRef && value.editable === false) return
        let entries = folder ? [
            {text: I18n.tr("Edit folder", I18n.rev), action: "editFolder"},
            {text: I18n.tr("Delete folder…", I18n.rev), action: "deleteFolder"}
        ] : [
            {text: I18n.tr("Open playlist", I18n.rev), action: "open"},
            {text: I18n.tr("Play now", I18n.rev), action: "play"},
            {text: I18n.tr("Shuffle", I18n.rev), action: "shuffle"},
            {text: I18n.tr("Add to queue", I18n.rev), action: "queue"},
            // A streaming service's playlist has no files to copy.
            {text: I18n.tr("Sync to device…", I18n.rev), action: "sync", enabled: value.local === true || value.server === true},
            {text: I18n.tr("Hide from sidebar", I18n.rev), action: "hide"}]
        if (!folder && Prefs.collectionsOn) entries.splice(4, 0, {text: I18n.tr("Add to collection…", I18n.rev), action: "collect", glyph: Icons.stack2})
        if (!folder && value.local) entries.push(
            {text: I18n.tr("Edit playlist", I18n.rev), action: "edit"},
            {text: I18n.tr("Delete…", I18n.rev), action: "deletePlaylist"})
        // A server's own that the account may change is edited and deleted there.
        else if (!folder && value.server && value.writable) entries.push(
            {text: I18n.tr("Edit playlist", I18n.rev), action: "edit"},
            {text: I18n.tr("Delete…", I18n.rev), action: "deletePlaylist"})
        // Any playlist goes to a file: its tracks as they stand here.
        if (!folder && value.playlistId > 0) entries.push({text: I18n.tr("Export…", I18n.rev), action: "export"},
            {text: I18n.tr("Export plain data…", I18n.rev), action: "exportPlain"})
        entries = entries.concat([
            {separator: true},
            {text: I18n.tr("Move up", I18n.rev), action: "move", value: -1},
            {text: I18n.tr("Move down", I18n.rev), action: "move", value: 1}])
        if (!folder) entries.push({separator:true},{text:I18n.tr("Move to folder…",I18n.rev),action:"moveFolder"})
        if (!folder && value.playlistId > 0)
            entries = entries.concat(JSON.parse(Offline.menu("playlist", JSON.stringify([value.playlistId]))).map(entry => ({text: entry.text, action: entry.act})))
        // A plugin's folder is deleted only where its plugin marks it deletable.
        if (folder && value.nativeRef) entries = [{text:I18n.tr("Edit folder",I18n.rev),action:"editNativeFolder"}]
            .concat(value.deletable ? [{text:I18n.tr("Delete folder…",I18n.rev),action:"deleteNativeFolder"}] : [])
        menu.entries = entries
        menu.x = left; menu.y = top; menu.open()
    }
    function move(by) {
        const folder = selected.rowKind === 1
        const catalog = JSON.parse(Playlists.catalogJson(""))
        const ids = folder ? catalog.folders.slice().sort((a, b) => a.position - b.position).map(item => item.id) : sidebar.beside(selected, catalog)
        const from = ids.indexOf(folder ? selected.folderId : selected.playlistId), to = from + by
        if (from < 0 || to < 0 || to >= ids.length) return
        const moved = ids.splice(from, 1)[0]; ids.splice(to, 0, moved)
        if (folder) Playlists.orderFolders(JSON.stringify(ids)); else Playlists.setCustomOrder(JSON.stringify(ids))
        sidebar.setOrder("custom")
    }
    // A plugin deletes its own folder and answers later, in the sources'
    // state, as the folder dialog reads it. The state is read only while
    // an answer is awaited.
    property var folderRequest: ({})
    property bool folderPending: false
    function deleteNativeFolder(source, reference, title) {
        folderRequest = {id: String(Date.now()) + ":folder.delete", source: source, ref: reference, title: title}
        Sources.command("native", source, JSON.stringify({action: "folder.delete", ref: reference, request_id: folderRequest.id}))
        folderAnswered()
    }
    function folderAnswered() {
        const asked = folderRequest
        if (!asked.id) return
        const said = (JSON.parse(Sources.snapshot || "{}").native_actions || {})[asked.source] || ({})
        folderPending = said.pending === true
        if (said.request_id !== asked.id || said.pending) return
        folderRequest = ({})
        if (!said.error) return Playlists.refresh()
        // A refusal is said in the question it answers, which may be asked again.
        deletion.provider = asked.source; deletion.reference = asked.ref
        deletion.title = asked.title; deletion.message = said.error
        deletion.open()
    }
    Connections { target: Sources; enabled: !!actions.folderRequest.id; function onSnapshotChanged() { actions.folderAnswered() } }
    Timer { interval: Motion.poll; running: actions.folderPending && !!actions.folderRequest.id; repeat: true; onTriggered: Sources.refresh() }
    Menu {
        id: menu; objectName: "playlistsMenu"
        heightLimit: actions.sidebar.height
        onChosen: index => {
            const item = entries[index], row = actions.selected
            // Offline happens where the listener is; the rows show how it goes.
            if ((item.action || "").startsWith("offline:")) return Offline.call(item.action.split(":")[1], "playlist", JSON.stringify([row.playlistId]))
            switch (item.action) {
            case "create": actions.createPlaylist(); break
            case "createSmart": SmartLists.editAsked(0, ""); break
            case "import": Navigation.go("playlistImport", 0); break
            case "folder": folderDialog.need().show(0, "", "accent"); break
            case "group": actions.sidebar.setGrouped(!actions.sidebar.grouped); break
            case "folders": actions.sidebar.setFolders(!actions.sidebar.folders); break
            case "sort": if (item.value === actions.sidebar.order && item.value !== "custom") actions.sidebar.reverseOrder(); else actions.sidebar.setOrder(item.value); break
            case "refresh": Playlists.refresh(); PlaylistManager.refreshServers(); break
            case "manage": Navigation.go("playlistManager", 0); break
            case "play": Playlists.play(row.playlistId, false); break
            case "shuffle": Playlists.play(row.playlistId, true); break
            case "queue": Playlists.queue(row.playlistId); break
            case "collect": Mixtapes.ask("playlist", JSON.stringify([row.playlistId])); break
            case "sync": if (DeviceSync.usePlaylist(row.playlistId)) Navigation.go("deviceSync", 0); break
            case "deletePlaylist":
                deletion.targetId = row.playlistId
                deletion.folder = false
                deletion.reference = ""
                deletion.title = I18n.trArgs("Delete “{}”?", [row.name], I18n.rev)
                deletion.message = row.server ? I18n.trArgs("Delete “{}” on {}? It leaves the server too.", [row.name, row.sourceName], I18n.rev)
                    : I18n.tr("This permanently removes the playlist and its saved order.", I18n.rev)
                deletion.open()
                break
            case "open": actions.sidebar.openPlaylist(row.playlistId); break
            case "edit": if (row.local || row.server) editDialog.need().show(row.playlistId); else actions.sidebar.openPlaylist(row.playlistId); break
            case "hide": Playlists.setVisible(row.playlistId, false); break
            case "export": PlaylistManager.exportList(row.playlistId, false); break
            case "exportPlain": PlaylistManager.exportList(row.playlistId, true); break
            case "moveFolder": folderDialog.need().move(row); break
            case "editNativeFolder": folderDialog.need().showNative(row); break
            case "file": Playlists.moveToFolder(row.playlistId, item.value); break
            case "move": actions.move(item.value); break
            case "editFolder": folderDialog.need().show(row.folderId, row.name, row.folderColor); break
            case "deleteFolder":
                deletion.targetId = row.folderId
                deletion.folder = true
                deletion.reference = ""
                deletion.title = I18n.trArgs("Delete “{}”?", [row.name], I18n.rev)
                deletion.message = I18n.tr("Playlists in this folder move to the root.", I18n.rev)
                deletion.open()
                break
            case "deleteNativeFolder":
                deletion.provider = row.source
                deletion.reference = row.nativeRef
                deletion.title = I18n.trArgs("Delete “{}”?", [row.name], I18n.rev)
                deletion.message = I18n.trArgs("Delete the folder “{}” from {}?", [row.name, row.sourceName], I18n.rev)
                deletion.open()
                break
            }
        }
    }
    ConfirmationDialog {
        id: deletion
        objectName: "playlistDeletionConfirmation"
        property int targetId: 0
        property bool folder: false
        // A plugin's folder: its source and reference, empty for the library's own.
        property string provider: ""
        property string reference: ""
        destructive: true
        confirmText: I18n.tr("Delete", I18n.rev)
        onConfirmed: reference ? actions.deleteNativeFolder(provider, reference, title)
            : folder ? Playlists.removeFolder(targetId) : Playlists.remove(targetId)
    }
    Deferred { id: folderDialog; sourceComponent: PlaylistFolderDialog {} }
    Deferred { id: editDialog; sourceComponent: PlaylistEditDialog {} }
}
