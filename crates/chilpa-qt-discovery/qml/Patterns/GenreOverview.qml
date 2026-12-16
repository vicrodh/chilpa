import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.artwork
import app.chilpa.discovery
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/Viewport.js" as Viewport
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../Components"

Item {
    id: overview
    property string key: ""
    property string filter: ""
    property string order: "name"
    property string name: ""
    property var about: ({})
    property bool loading: false
    // The page whose margin holds the scrollbar: hover reaches it there.
    property Item scrollbarOverlay: null
    property Component artistsContent
    // The Customize dialog, handed in by the screen (GenreSectionChoices).
    property Component customizer
    readonly property bool ready: !loading && layoutReady
    readonly property alias scrollView: view
    readonly property var summary: about.summary || ({})
    readonly property var subgenres: (about.items || []).slice(0, Metrics.discoveryPreview)
    readonly property url chosenImage: Artwork.genreHeader(key, Artwork.rev)
    readonly property bool customImage: chosenImage.toString() !== ""
    readonly property var art: about.art || ({})
    readonly property bool defaultImage: !customImage && headerArt.source !== ""
    property bool layoutReady: false
    function settleLayout() {
        for (const slot of body.children) if (slot.settle) slot.settle()
        body.forceLayout(); layoutReady = true
    }
    Component.onCompleted: Qt.callLater(settleLayout)
    onAboutChanged: { layoutReady = false; Qt.callLater(settleLayout) }
    onWidthChanged: { layoutReady = false; Qt.callLater(settleLayout) }
    readonly property real albumShelfHeight: CardLayout.cardWidth + Metrics.cardTextHeight + Metrics.cardTextGap + Metrics.cardRing * 2 + Metrics.gap8 // derived: one card row and its focus rings
    signal activated(var entry)
    signal browseRequested(string section)
    signal playRequested()
    PageLifetime { id:shelfLifetime }
    function showShelf(loader,wanted) {
        if (wanted) loader.active=true
        else shelfLifetime.cancel(loader)
    }
    function inView(item) {
        const top = Viewport.topIn(item, view.contentItem)
        return layoutReady && visible && top + item.height > view.contentY && top < view.contentY + view.height
    }
    // The sections between the description and the genre tags, in the
    // order chosen in Customize. Rows are patched by id, so a move or a
    // toggle keeps every other section mounted.
    GenreSectionChoices { id: choices; dialog: overview.customizer }
    function customize() { choices.customize() }
    KeyedModel { id: shownSections; items: choices.shown }
    // A Column leaves an empty item unplaced, at a stale y: it would start
    // where the last placed item before it ends. The body is the content's top.
    function startOf(item) {
        let start = 0
        for (const child of body.children) {
            if (child === item) break
            if (child.visible && child.width > 0 && child.height > 0) start = child.y + child.height + body.spacing
        }
        return item.visible && item.height > 0 ? item.y : start
    }
    // A plugin section placed within a card's height of the viewport, even
    // one still empty because nothing was read yet.
    function pluginsNear() {
        for (const slot of body.children) {
            if (slot.plugin !== true) continue
            const start = startOf(slot)
            if (start <= view.contentY + view.height + Metrics.sceneCardHeight && start + slot.height + Metrics.sceneCardHeight >= view.contentY) return true
        }
        return false
    }
    GenrePluginShelves {
        id: plugins
        genreKey: overview.key
        viewport: view
        nearViewport: overview.layoutReady && overview.visible && overview.pluginsNear()
    }

    Flickable {
        id: view
        objectName: "genreOverviewScroll"
        anchors.fill: parent; contentWidth: width; contentHeight: body.height
        clip: true; boundsBehavior: Flickable.StopAtBounds
        ScrollBar.vertical: ViewportScrollBar { objectName: "genreOverviewScrollbar"; gutter: Metrics.pageGutter; overlayParent: overview.scrollbarOverlay }
        Column {
            id: body
            objectName: "genreOverviewBody"
            width: view.width
            spacing: Metrics.gap24
            Item {
                id: hero
                objectName: "genreHero"
                width: parent.width; height: Metrics.discoveryHeroHeight
                GenreArtModel { id: headerArt; objectName: "genreDefaultHeader"; key: overview.art.key || ""; header: true; active: !overview.customImage && overview.inView(hero) }
                DiscoveryMosaic {
                    anchors.fill: parent; activeImages: overview.inView(hero)
                    images: overview.customImage ? [overview.chosenImage] : overview.defaultImage ? [headerArt.source] : []
                    credit: overview.defaultImage ? [overview.art.credit,overview.art.license,overview.art.licenseUrl,overview.art.page].filter(Boolean).join("\n") : ""
                    tint: Array.from(overview.name).reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) % 65521, 0) // derived: the genre card's stable hash
                }
                Rectangle {
                    anchors.fill: parent; radius: Metrics.radiusCard
                    gradient: Gradient {
                        GradientStop { position: 0; color: "transparent" }
                        GradientStop { position: 1; color: Theme.color.overlayScrim }
                    }
                }
                IconButton {
                    objectName: "genreChooseImage"
                    anchors.top: parent.top; anchors.right: parent.right; anchors.margins: Metrics.gap16
                    glyph: Icons.pencil; tone: "overlay"; round: true
                    tip: I18n.tr("Genre images", I18n.rev)
                    onClicked: { imageEditor.replace(artworkEditor, true); imageEditor.item.open() }
                }
                RetiringLoader { id: imageEditor }
                Component { id: artworkEditor; GenreArtworkEditor { key: overview.key; artKey: overview.art.key || ""; onClosed: imageEditor.replace(null, false) } }
                Column {
                    anchors.left: parent.left; anchors.right: parent.right; anchors.bottom: parent.bottom; anchors.margins: Metrics.gap24
                    spacing: Metrics.gap12
                    Text { width: parent.width; text: overview.name; textFormat: Text.PlainText; wrapMode: Text.WrapAtWordBoundaryOrAnywhere; maximumLineCount: 2; elide: Text.ElideRight; font.pointSize: Type.title; font.weight: Type.semibold; color: Theme.color.backdropText }
                    Text { width: parent.width; text: I18n.trCount("{} album in your library", "{} albums in your library", overview.summary.albums || 0, I18n.rev); font.pointSize: Type.body; color: Theme.color.backdropTextMuted }
                    Flow {
                        width: parent.width; spacing: Metrics.gap8
                        PillButton { objectName: "genrePlay"; text: I18n.tr("Play", I18n.rev); kind: "primary"; enabled: (overview.summary.albums || 0) + (overview.summary.looseTracks || 0) > 0; onClicked: overview.playRequested() }
                        PillButton { text: I18n.tr("Tracks", I18n.rev); kind: "backdrop"; onClicked: overview.browseRequested("tracks") }
                        PillButton { text: I18n.tr("Subgenres", I18n.rev); kind: "backdrop"; visible: (overview.about.total || 0) > 0; onClicked: overview.browseRequested("subgenres") }
                    }
                }
            }
            Text {
                objectName: "genreDescription"
                width: parent.width; visible: text !== ""
                text: overview.about.description || ""; textFormat: Text.PlainText; wrapMode: Text.WordWrap
                font.pointSize: Type.body; color: Theme.color.textSecondary
            }
            Repeater {
                model: shownSections
                onItemRemoved: (index, item) => shelfLifetime.cancel(item)
                Loader {
                    required property string key
                    readonly property bool plugin: key === "releases" || key === "discovery"
                    objectName: "genreSection:" + key
                    width: body.width
                    // An empty section takes no room. Its own `visible` would read back the page's while the page waits hidden.
                    readonly property bool shown: !!item && !item.empty
                    visible: shown
                    height: shown ? item.implicitHeight : 0
                    sourceComponent: ({albums: albumSection, artists: artistSection, releases: plugins.releases, discovery: plugins.artists, subgenres: subgenreSection})[key] || null
                    function settle() { if (item && item.settle) item.settle() }
                }
            }
            Text {
                objectName: "genreTags"
                width: parent.width; visible: (overview.about.resolutions || []).length > 0
                text: I18n.tr("Your genre tags", I18n.rev) + ": " + (overview.about.resolutions || []).map(record => record.original).join(" · ")
                textFormat:Text.PlainText; wrapMode:Text.WordWrap; maximumLineCount:2; elide:Text.ElideRight
                font.pointSize:Type.meta; color:Theme.color.textTertiary
            }
        }
    }
    Component {
        id: albumSection
        Column {
            readonly property bool empty: false
            spacing: Metrics.gap24
            Row {
                width: parent.width; spacing: Metrics.gap12
                Text { width: Math.max(0, parent.width - allAlbums.width - parent.spacing); anchors.verticalCenter: parent.verticalCenter; text: I18n.tr("Albums in your library", I18n.rev); elide: Text.ElideRight; font.pointSize: Type.section; font.weight: Type.semibold; color: Theme.color.textPrimary }
                PillButton { id: allAlbums; objectName:"genreAllAlbums"; text: I18n.tr("See all", I18n.rev); kind: "ghost"; onClicked: overview.browseRequested("albums") }
            }
            Loader {
                id: albums
                objectName: "genreAlbumShelf"
                width: parent.width; height: overview.albumShelfHeight
                readonly property bool wantedActive:overview.inView(albums)
                active:false
                onWantedActiveChanged:overview.showShelf(albums,wantedActive)
                sourceComponent: Item {
                    AlbumGridModel { id: records; objectName:"genreAlbumModel"; kind:"discovery"; key:overview.key; filter:overview.filter; order:overview.order.replace("name", "title"); maxRows:1; columns:grid.columns; contentRev:Library.contentRev + Library.remoteRev }
                    AlbumGrid { id:grid; anchors.fill:parent; model:records; visible:records.ready && records.error === ""; onOpen: albumId => Navigation.go("album", albumId) }
                    ShelfSkeleton { objectName:"genreAlbumsLoading"; anchors.fill:parent; visible:!records.ready }
                    Column {
                        objectName:"genreAlbumsMessage"
                        anchors.centerIn:parent; spacing:Metrics.gap12
                        visible:records.ready && (records.error !== "" || records.albums === 0)
                        Text { text:records.error || I18n.tr("No albums in this selection", I18n.rev); color:Theme.color.textSecondary; font.pointSize:Type.body }
                        PillButton { objectName:"genreAlbumsRetry"; anchors.horizontalCenter:parent.horizontalCenter; visible:records.error !== ""; text:I18n.tr("Retry", I18n.rev); onClicked:records.retry() }
                    }
                }
            }
        }
    }
    Component {
        id: artistSection
        Column {
            readonly property bool empty: false
            spacing: Metrics.gap24
            Row {
                width: parent.width; spacing: Metrics.gap12
                Text { width: Math.max(0, parent.width - allArtists.width - parent.spacing); anchors.verticalCenter: parent.verticalCenter; text: I18n.tr("Artists in your library", I18n.rev); elide: Text.ElideRight; font.pointSize: Type.section; font.weight: Type.semibold; color: Theme.color.textPrimary }
                PillButton { id: allArtists; text: I18n.tr("See all", I18n.rev); kind: "ghost"; onClicked: overview.browseRequested("artists") }
            }
            Loader {
                id: artists
                objectName: "genreArtistShelf"
                width: parent.width; height: Metrics.sceneCardHeight + Metrics.sceneRowGap
                readonly property bool wantedActive:overview.inView(artists)
                active:false
                onWantedActiveChanged:overview.showShelf(artists,wantedActive)
                sourceComponent: overview.artistsContent
            }
        }
    }
    Component {
        id: subgenreSection
        Column {
            id: subgenrePart
            readonly property bool empty: overview.subgenres.length === 0
            function settle() { subgenreGrid.forceLayout(); subgenrePart.forceLayout() }
            spacing: Metrics.gap24
            Row {
                width: parent.width; spacing: Metrics.gap12
                Text { width: Math.max(0, parent.width - allSubgenres.width - parent.spacing); anchors.verticalCenter: parent.verticalCenter; text: I18n.tr("Subgenres", I18n.rev); elide: Text.ElideRight; font.pointSize: Type.section; font.weight: Type.semibold; color: Theme.color.textPrimary }
                PillButton { id:allSubgenres; text:I18n.tr("See all", I18n.rev); kind:"ghost"; onClicked:overview.browseRequested("subgenres") }
            }
            Flow {
                id: subgenreGrid
                width: parent.width; spacing: Metrics.gap12
                readonly property int columns: Math.max(1, Math.floor((width + spacing) / Metrics.sceneCardWidth))
                Repeater {
                    model: overview.subgenres
                    DiscoveryEntry {
                        id: tile
                        required property var modelData
                        width: (parent.width - parent.spacing * (parent.columns - 1)) / parent.columns
                        height: Metrics.sceneCardHeight
                        entry: modelData; detail:I18n.trCount("{} album", "{} albums", modelData.albums || 0, I18n.rev)
                        activeImages: overview.inView(tile)
                        onClicked: overview.activated(modelData)
                    }
                }
            }
        }
    }
}
