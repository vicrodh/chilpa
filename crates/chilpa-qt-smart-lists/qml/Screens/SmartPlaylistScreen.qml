import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.smart.lists
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/playlists/qml/Patterns"

// A smart playlist: a playlist's page whose tracks its rules chose when it
// was opened. It does not change under the listener: the rules run again on
// Refresh, on saving them, and on the next visit. The Home's lists of the
// week open here too: they have no rules to edit, and stay until Monday.
Item {
    id: page
    clip: true
    readonly property alias scrollView: trackList.rows

    // Its own route's, not the window's: while it leaves, the window is
    // already somewhere else.
    property int listId: parent?.routeId || 0
    readonly property bool weekly: listId < 0
    property int visit: -1
    readonly property var said: SmartLists.shown === listId ? JSON.parse(SmartLists.page || "{}") : ({})
    readonly property bool read: said.id !== undefined
    readonly property bool gone: read && said.id === 0
    readonly property var covers: said.covers || []
    readonly property bool contrasted: SettingsModel.albumHeader !== "off" && covers.length > 0 && !Theme.ambient
    readonly property string rules: read && !gone && !weekly ? (said.rules.length > 1 ? said.mode + ": " : "") + (said.rules.length > 0 ? said.rules.join(" · ") : I18n.tr("The whole library", I18n.rev)) : ""
    // Why there is nothing: what is wrong, or what the rules leave out.
    readonly property string nothing: !read ? "" : gone ? I18n.tr("that list is gone", I18n.rev) : said.error || said.empty || ""

    property bool made: false
    function arrive() { if (made && listId !== 0) { if (visit >= 0) find.clear(); visit = SmartLists.open(listId) } }
    // The header grows when its rules are read. A view at its top stays
    // there; one that was moved, by hand or by Back, is left alone.
    property bool atTop: true
    readonly property real intro: trackList.introHeight
    onIntroChanged: if (atTop) Qt.callLater(land)
    function land() { trackList.rows.forceLayout(); trackList.rows.positionViewAtBeginning(); atTop = true }
    Connections {
        target: trackList.rows
        function onContentYChanged() { page.atTop = trackList.rows.contentY <= trackList.rows.originY + 1 } // derived: less than a pixel off is the top
    }
    Component.onCompleted: { made = true; arrive() }
    Component.onDestruction: SmartLists.leave(visit)
    onListIdChanged: arrive()

    function use(action) { SmartLists.useList(listId, action) }

    TrackListModel {
        id: tracks
        objectName: "smartTracks"
        kind: "smartPlaylist"
        albumId: page.listId
        filterRev: SmartLists.evaluated
        playingPath: Player.path
        key: find.typed
    }
    AlbumHeaderBackground {
        width: page.width
        y: trackList.rows.headerItem ? trackList.rows.headerItem.y - trackList.rows.contentY : 0
        height: Metrics.contentTop + hero.height + Metrics.gap16
        art: page.covers.length > 0 ? page.covers[0] : ""
        mode: SettingsModel.albumHeader
    }

    Column {
        id: column
        parent: trackList.rows.headerItem || page
        y: Metrics.contentTop
        width: trackList.width
        spacing: Metrics.gap16

        PlaylistHeader {
            id: hero
            objectName: "smartHero"
            width: parent.width
            name: page.said.name || ""
            sourceName: page.weekly ? I18n.tr("Playlist of the week", I18n.rev) : I18n.tr("Smart playlist", I18n.rev)
            covers: page.covers
            meta: !page.read ? "" : [tracks.summary, page.said.at ? I18n.trArgs("Evaluated {}", [new Date(page.said.at * 1000).toLocaleTimeString(Qt.locale(), Locale.ShortFormat)], I18n.rev) : ""].filter(part => part !== "").join(" · ")
            description: [page.rules, (page.said.bounds || []).join(" · "), page.said.description || ""].filter(part => part !== "").join("\n")
            canPlay: (page.said.count || 0) > 0
            contrasted: page.contrasted
            // Rows found by what is typed are what plays, as on any playlist.
            onPlay: find.typed !== "" ? tracks.playAll(false) : page.use("play")
            onShuffle: find.typed !== "" ? tracks.playAll(true) : page.use("shuffle")
            onContext: (left, top) => { const at = hero.mapToItem(page, left, top); actions.show(at.x, at.y) }
        }

        Rectangle { width: parent.width; height: 1; color: Theme.color.strokeHairline }

        Item {
            visible: page.read && !page.gone
            width: parent.width
            height: visible ? Math.max(tools.height, find.height) : 0
            Row {
                id: tools
                anchors.verticalCenter: parent.verticalCenter
                spacing: Metrics.gap8
                PillButton { objectName: "smartSave"; glyph: Lucide.save; iconFamily: Lucide.font; text: I18n.tr("Save", I18n.rev); enabled: (page.said.count || 0) > 0; onClicked: SmartLists.freezeAsked(page.listId, page.said.name) }
                PillButton { objectName: "smartRefresh"; visible: !page.weekly; glyph: Icons.refresh; text: I18n.tr("Refresh", I18n.rev); enabled: !SmartLists.loading; onClicked: SmartLists.refresh() }
                PillButton { objectName: "smartEdit"; visible: !page.weekly; glyph: Icons.adjustmentsHorizontal; text: I18n.tr("Edit rules…", I18n.rev); onClicked: SmartLists.editAsked(page.listId, "") }
            }
            Text {
                objectName: "smartHint"
                anchors.left: tools.right
                anchors.leftMargin: Metrics.gap12
                anchors.right: find.left
                anchors.rightMargin: Metrics.gap16
                anchors.verticalCenter: parent.verticalCenter
                elide: Text.ElideRight
                text: page.weekly ? I18n.tr("Other tracks come on Monday. Save it to keep these.", I18n.rev) : I18n.tr("Rules choose these tracks. Click Refresh to update.", I18n.rev)
                font.pointSize: Type.meta
                color: Theme.color.textTertiary
            }
            SettledSearchField {
                id: find
                objectName: "smartSearch"
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                width: Metrics.screenSearch
            }
        }
        Text {
            objectName: "smartNothing"
            visible: page.nothing !== ""
            width: parent.width
            text: page.nothing
            textFormat: Text.PlainText
            wrapMode: Text.WordWrap
            font.pointSize: Type.body
            color: Theme.color.textSecondary
        }
    }

    TrackList {
        id: trackList
        anchors.fill: parent
        anchors.leftMargin: Metrics.contentX
        anchors.rightMargin: Metrics.contentX
        scrollbarOverlay: page
        scrollbarEdge: page.width - Metrics.contentX - Metrics.gap12
        scrollGutter: 0
        introHeight: column.y + column.height + Metrics.gap16
        bottomInset: Metrics.contentBottom
        header: tracks.count > 0
        model: tracks
        sortable: false
    }

    QueueMenu {
        id: actions
        model: tracks
        laterLabel: page.said.name || ""
        canExport: (page.said.count || 0) > 0
        onExportList: plain => SmartLists.exportList(page.listId, plain)
        beside: !Prefs.collectionsOn || page.gone || page.weekly ? [] : [{ text: I18n.tr("Add to collection…", I18n.rev), act: "collect", glyph: Icons.stack2, extra: true }]
        extras: page.gone || page.weekly ? [] : [{ separator: true }, { text: I18n.tr("Delete…", I18n.rev), act: "delete", extra: true }]
        onExtraChosen: entry => { if (entry.act === "collect") Mixtapes.ask("smart", JSON.stringify([page.listId])); else SmartLists.deleteAsked(page.listId, page.said.name) }
    }
}
