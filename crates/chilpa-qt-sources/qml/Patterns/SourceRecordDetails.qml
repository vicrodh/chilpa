import "qrc:/qt/qml/app/chilpa/playlists/qml/Components"
import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.artwork
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

Column {
    id: details
    property double cardId: 0
    property var trackModel
    property bool selecting: false
    signal artwork()
    signal artworkMenu(real left, real top)
    signal selectToggle()
    signal context(real left, real top)
    property var record
    // Read again too when the listener chooses its cover or takes one away.
    readonly property var info: cardId < 0 ? JSON.parse(Sources.cardHeader(cardId, Library.remoteRev + Artwork.rev) || "{}") : ({})
    readonly property bool canFavorite: /^(album|playlist|artist):/.test(info.ref || "") && info.editable !== true
    readonly property bool playlist: info.kind === "playlist" || /^playlist:/.test(info.ref || "")
    // The header's text is white over the cover's darkened field. On the
    // dynamic background a record keeps it white where the veil is dark, as
    // QBZ's album page does; over a light theme's light veil, and always for
    // a playlist, as QBZ's playlist page, it reads in the theme's own colors.
    readonly property bool field: SettingsModel.albumHeader !== "off" && !!record && String(record.art) !== "" && !Theme.ambient
    readonly property bool contrasted: field || (Theme.ambient && Theme.dark && !playlist)
    signal information()
    signal genresRequested()
    readonly property real heroHeight: heading.height
    // What the page puts in the header's row of chips and at the right end
    // of its buttons, and the item it made there.
    property Component chipTail: null
    property Component trailing: null
    readonly property Item trailingItem: heading.trailingItem
    // A card whose plugin is gone has no header here: the page shows its own.
    readonly property bool shown: cardId < 0 && !!info.plugin
    visible: shown
    onInfoChanged: if (playlistEditor.visible) playlistEditor.info = JSON.parse(Sources.cardPage(cardId, Library.remoteRev) || "{}")
    SourcePlaylistEditor { id: playlistEditor }
    SourcePageHeader { id: heading; record: details.record; selecting: details.selecting; onArtwork: details.artwork(); onArtworkMenu: (left, top) => { const at = heading.mapToItem(details, left, top); details.artworkMenu(at.x, at.y) }; onSelectToggle: details.selectToggle(); onContext: (left, top) => details.context(left, top); width: parent.width; currentPage: true; externalInformation: true; onInformation: details.information(); onGenresRequested: details.genresRequested(); contrasted: details.contrasted; cardId: details.cardId; chipTail: details.chipTail; trailing: details.trailing; actionTail: details.info.editable === true || details.info.copyable === true ? playlistTools : null; playbackModel: details.trackModel || ({count:0,summary:""}); info: Object.assign({}, details.info, {title: details.record ? details.record.title : details.info.title, art: details.record ? details.record.art : details.info.art}) }
    // Editing or copying a playlist of the source's, after the header's buttons.
    Component {
        id: playlistTools
        Row {
            spacing: Metrics.gap8
            PillButton { visible: details.info.editable === true; text: I18n.tr("Edit playlist", I18n.rev); kind: details.contrasted ? "backdrop" : "secondary"; onClicked: playlistEditor.begin(JSON.parse(Sources.cardPage(details.cardId, Library.remoteRev) || "{}"), "update") }
            PillButton { visible: details.info.copyable === true; text: I18n.tr("Copy playlist", I18n.rev); kind: details.contrasted ? "backdrop" : "secondary"; onClicked: playlistEditor.begin(details.info, "copy") }
        }
    }
}
