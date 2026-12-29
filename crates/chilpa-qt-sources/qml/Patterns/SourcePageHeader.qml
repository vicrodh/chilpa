import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/TextLinks.js" as TextLinks
import app.chilpa
import app.chilpa.details
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/details/qml/Components"
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"

// A source's page head: cover, source, title, artist, a line of facts, a
// row of small chips, the description and the buttons. A record's
// description takes two lines that end in "Read more"; other pages keep
// three and a button under them. A record page puts its own chips after the
// label, its own buttons after these and its tools at the end of the row.
Column {
    id: header
    property var info: ({})
    property Component chipTail: null
    property Component actionTail: null
    property Component trailing: null
    readonly property alias trailingItem: trailingSlot.item
    readonly property color ink: contrasted ? Theme.color.backdropTextMuted : Theme.color.textSecondary
    property string tracksKey: ""
    property bool currentPage: false
    property bool contrasted: false
    property bool externalInformation: false
    signal information()
    signal genresRequested()
    signal artwork()
    // A right click on the cover, where the pointer is in the header.
    signal artworkMenu(real left, real top)
    signal selectToggle()
    signal context(real left, real top)
    property bool selecting: false
    property var record
    TrackListModel { id: tracks; kind: header.tracksKey ? "source" : ""; key: header.tracksKey; filterRev: Library.remoteRev + Library.remoteArtRev }
    readonly property var sourceInfo: (JSON.parse(Sources.snapshot || "{}").panels || []).find(p => p.id === info.plugin) || ({name: info.plugin || ""})
    function follow(link) {
        if (/^(album|playlist):/.test(link)) {
            const id = Sources.referenceCard(info.plugin, link)
            if (id) Navigation.go("album", id)
        } else if (/^(artist|label):[^:]+/.test(link)) Navigation.goKey("source", info.plugin + " native:" + link)
        else if (/^https?:\/\//.test(link)) Qt.openUrlExternally(link)
    }
    spacing: Metrics.gap12
    property var playbackModel: tracks
    property double cardId: 0
    readonly property bool artist: info.kind === "artist"
    function favorite() { Sources.command("native", info.plugin, JSON.stringify({action:"favorite",ref:info.ref,on:!info.favorite})) }
    // How wide a Flow's first row is when it has the whole room.
    function firstRow(flow, room) {
        let used = 0
        for (const kid of flow.children) {
            if (!kid.visible || kid.width <= 0) continue
            const next = used ? used + flow.spacing + kid.width : kid.width
            if (used && next > room) break
            used = next
        }
        return used
    }
    Item {
        width: parent.width
        implicitHeight: Math.max(portrait.height, body.height)
        ArtTile {
            id: portrait
            fallbackGlyph: Lucide.imageFallback(header.info.image_fallback || (header.artist ? "user-star" : ""))
            fallbackFamily: Lucide.font
            contain: header.info.art_fit === "contain" || !!header.info.chosen_art
            width: Math.floor(Math.min(Metrics.heroArt, parent.width / 3)); height: width // derived: keep room for the text on narrow windows, on whole pixels
            radius: header.artist ? width / 2 : Metrics.radiusCard // derived: circular artist portrait
            // A cover the listener chose wins over the one the source has.
            source: header.info.chosen_art || (header.info.plugin && header.info.image ? Sources.art(header.info.plugin, header.info.image, Library.remoteArtRev) : header.info.art || "")
        }
        AnimatedCover {
            anchors.fill: portrait
            visible: portrait.fallbackGlyph === "" && (header.info.art_colors || []).length >= 3 && !portrait.ready
            colors: header.info.art_colors || []
            label: header.info.title || ""
        }
        HoverHandler { parent: portrait; cursorShape: Qt.PointingHandCursor }
        TapHandler { parent: portrait; onTapped: header.artwork() }
        TapHandler { parent: portrait; acceptedButtons: Qt.RightButton; onTapped: (point) => { const at = portrait.mapToItem(header, point.position.x, point.position.y); header.artworkMenu(at.x, at.y) } }
        Column {
            id: body; anchors.left: portrait.right; anchors.leftMargin: Metrics.heroGap; anchors.right: parent.right; spacing: Metrics.gap8
            Row {
                spacing: Metrics.gap6
                SourceIcon { sourceInfo: ({icon: header.sourceInfo.icon_image || header.sourceInfo.icon || ""}) }
                Text { text: header.sourceInfo.name || ""; textFormat: Text.PlainText; color: header.contrasted ? Theme.color.backdropText : Theme.color.textSecondary; font.pointSize: Type.meta }
            }
            AdvisoryTitle {
                width: parent.width; text: header.info.title || ""; wrapMode: Text.Wrap
                aiGenerated: header.info.kind === "album" && (header.record ? header.record.aiGenerated === true : header.info.ai_generated === true)
                explicitContent: header.info.kind === "album" && (header.record ? header.record.explicitContent === true : header.info.explicit === true)
                font.pointSize: Type.display; font.weight: Type.bold; color: header.contrasted ? Theme.color.backdropText : Theme.color.textPrimary
            }
            PeopleLine {
                width: parent.width; visible: header.cardId !== 0; contrasted: header.contrasted; color: header.contrasted ? Theme.color.backdropText : Theme.color.textSecondary
                people: header.record && header.record.artistInformation !== undefined ? JSON.parse(header.record.artistInformation || "{}")
                    : header.cardId ? JSON.parse(AlbumActions.artistInformation(header.cardId, Library.contentRev + Library.remoteRev) || "{}") : ({})
                onMore: Details.show()
            }
            Text {
                visible: header.cardId === 0 && !!header.info.artist; text: header.info.artist || ""; textFormat: Text.PlainText
                color: header.contrasted ? Theme.color.backdropText : Theme.color.textSecondary; font.pointSize: Type.body
                HoverHandler { cursorShape: header.info.artist_ref ? Qt.PointingHandCursor : Qt.ArrowCursor }
                TapHandler { enabled: !!header.info.artist_ref; onTapped: header.follow(header.info.artist_ref) }
            }
            // Date, songs and length, then the quality after its icon, then the discs.
            Flow {
                width: parent.width; spacing: Metrics.gap6
                Text {
                    id: facts
                    readonly property string quality: header.info.quality_label || ""
                    readonly property string discs: header.record && header.record.discs || ""
                    readonly property string joined: [header.info.released || header.info.release_date || "", header.playbackModel.summary || "", header.info.kind !== "album" || !header.record ? header.info.genre || "" : "", quality ? "" : discs].filter(Boolean).join(" · ")
                    visible: text !== ""; width: Math.min(implicitWidth, parent.width); wrapMode: Text.Wrap
                    text: joined + (quality && joined ? " ·" : ""); textFormat: Text.PlainText; font.pointSize: Type.meta; color: header.ink
                }
                Row {
                    visible: facts.quality !== ""; spacing: Metrics.gap4
                    QualityIcon { tier: header.info.quality_tier || 0; anchors.verticalCenter: parent.verticalCenter }
                    Text { text: [facts.quality, facts.discs].filter(Boolean).join(" · "); textFormat: Text.PlainText; font.pointSize: Type.meta; color: header.ink }
                }
            }
            // A state worth saying: it cannot play, its read failed, it is on its way.
            Text { width: parent.width; visible: text !== ""; text: header.record && header.record.info || ""; textFormat: Text.PlainText; wrapMode: Text.Wrap; font.pointSize: Type.meta; color: header.contrasted ? Theme.color.backdropTextMuted : Theme.color.textTertiary }
            Flow {
                id: chips
                objectName: "albumChips"
                readonly property var links: header.record && header.info.kind === "album" ? JSON.parse(header.record.genreLinks || "{}") : ({})
                // The source's page for the label, or Chilpa's, which has this record only when it is integrated.
                readonly property bool labelled: header.cardId !== 0 && (!!header.info.label_ref || !!header.info.label && links.integrated === true)
                width: parent.width; spacing: Metrics.gap6
                visible: genres.shown || labelled || !!header.chipTail
                AlbumGenreLine {
                    id: genres
                    width: Math.min(naturalWidth, chips.width); contrasted: header.contrasted
                    document: chips.links
                    onMoreRequested: header.genresRequested()
                }
                PillButton {
                    objectName: "albumLabel"; visible: chips.labelled; compact: true; maximumWidth: chips.width
                    glyph: Icons.disc; text: header.info.label || I18n.tr("Label", I18n.rev); kind: header.contrasted ? "backdrop" : "secondary"
                    onClicked: {
                        if (header.info.label_ref) header.follow(header.info.label_ref)
                        else Navigation.goKey("labels", JSON.stringify({ kind: "label", name: header.info.label }))
                    }
                }
                Loader { visible: item !== null; width: item ? Math.min(item.naturalWidth, chips.width) : 0; sourceComponent: header.chipTail }
            }
            FontMetrics { id: descriptionFont; font: description.font }
            Text { id: description; width: parent.width; height: Math.min(implicitHeight, descriptionFont.height * 3); clip: true; visible: !header.record && !!header.info.description; text: visible ? TextLinks.render(header.info.description, hoveredLink, color, header.contrasted ? color : Theme.color.accentHover) : ""; textFormat: Text.RichText; wrapMode: Text.WordWrap; maximumLineCount: 3; elide: Text.ElideRight; font.pointSize: Type.body; color: header.contrasted ? Theme.color.backdropText : Theme.color.textSecondary; onLinkActivated: link => header.follow(link) } // derived: cap the preview at three font lines
            PillButton { objectName: "readMoreButton"; visible: description.visible && description.implicitHeight > description.height; text: I18n.tr("Read more", I18n.rev); kind: header.contrasted ? "backdrop" : "ghost"; onClicked: header.externalInformation ? header.information() : biography.open() }
            // A record's: two lines, then "Read more" at the end of the second when there is more.
            Text {
                id: preview
                readonly property real room: truncated ? more.implicitWidth + Metrics.gap6 : 0
                width: parent.width; visible: !!header.record && !!header.info.description
                text: visible ? TextLinks.styled(header.info.description, hoveredLink, color, header.contrasted ? color : Theme.color.accentHover) : ""
                textFormat: Text.StyledText; wrapMode: Text.WordWrap; maximumLineCount: 2; elide: Text.ElideRight
                font.pointSize: Type.body; color: header.contrasted ? Theme.color.backdropText : Theme.color.textSecondary; linkColor: color
                onRoomChanged: forceLayout()
                onLineLaidOut: line => { if (line.number === maximumLineCount - 1) line.width = width - room }
                onLinkActivated: link => header.follow(link)
                HoverHandler { cursorShape: preview.hoveredLink ? Qt.PointingHandCursor : Qt.ArrowCursor }
                Text {
                    id: more
                    objectName: "readMore"
                    anchors.right: parent.right; anchors.bottom: parent.bottom; visible: preview.truncated
                    text: I18n.tr("Read more", I18n.rev); textFormat: Text.PlainText; font: preview.font
                    color: moreHover.hovered ? Theme.color.accentHover : Theme.color.accent
                    HoverHandler { id: moreHover; cursorShape: Qt.PointingHandCursor }
                    TapHandler { onTapped: header.externalInformation ? header.information() : biography.open() }
                }
            }
            // The page's tools sit at the right end of the buttons' first row while
            // it has room for them, else on a line of their own under the buttons.
            Item {
                id: buttonRow
                readonly property bool inline: !trailingSlot.item || header.firstRow(buttons, width) + Metrics.gap16 + trailingSlot.width <= width
                width: parent.width; height: inline ? Math.max(buttons.height, trailingSlot.height) : buttons.height + Metrics.gap8 + trailingSlot.height
                Flow {
                    id: buttons
                    width: parent.width - (buttonRow.inline && trailingSlot.item ? trailingSlot.width + Metrics.gap16 : 0); spacing: Metrics.gap8
                    PillButton { objectName: "albumPlay"; visible: header.playbackModel.count > 0; text: I18n.tr("Play", I18n.rev); kind: "primary"; glyph: Icons.playerPlayFilled; filled: true; onClicked: header.playbackModel.playAll(false) }
                    IconButton { objectName: "albumShuffle"; visible: header.playbackModel.count > 0; round: true; tone: header.contrasted ? "overlay" : "secondary"; glyph: Icons.arrowsShuffle; tip: I18n.tr("Shuffle", I18n.rev); onClicked: header.playbackModel.playAll(true) }
                    IconButton { objectName: "radioAction"; visible: !!header.info.radio_id; round: true; tone: header.contrasted ? "overlay" : "secondary"; glyph: Lucide.radio; iconFamily: Lucide.font; tip: header.artist ? I18n.tr("Artist radio", I18n.rev) : I18n.tr("Album radio", I18n.rev); onClicked: AlbumActions.play(header.info.radio_id, false) }
                    FavoriteButton {
                        clock: Pulse
                        objectName: "sourceFavorite"
                        visible: !!header.info.ref && header.info.editable !== true && header.info.favorite_supported !== false
                        round: true; tone: header.contrasted ? "overlay" : "secondary"
                        glyph: header.info.favorite ? Icons.heartFilled : Icons.heart
                        filled: header.info.favorite === true; checked: header.info.favorite === true
                        heart: true
                        busy: Sources.favoritePending(header.info.plugin || "", header.info.ref || "", Sources.revision)
                        tip: header.info.favorite ? I18n.tr("Remove from favorites", I18n.rev) : I18n.tr("Add to favorites", I18n.rev)
                        onClicked: header.favorite()
                    }
                    IconButton { visible: header.info.refreshable === true; round: true; glyph: Icons.refresh; tip: I18n.tr("Refresh mix", I18n.rev); onClicked: Sources.command("native", header.info.plugin, JSON.stringify({action:"mix.refresh",ref:header.info.ref})) }
                    IconButton {
                        objectName: "sourceLibraryMembership"
                        visible: header.info.library_supported === true
                        round: true
                        tone: header.contrasted ? "overlay" : "secondary"
                        glyph: Icons.books
                        checked: header.info.in_library === true
                        tip: header.info.in_library ? I18n.tr("Remove from library", I18n.rev) : I18n.tr("Add to library", I18n.rev)
                        onClicked: Sources.command("native", header.info.plugin, JSON.stringify({action:"library",ref:header.info.ref,on:!header.info.in_library}))
                    }
                    IconButton { objectName: "albumInformation"; round: true; tone: header.contrasted ? "overlay" : "secondary"; glyph: Icons.infoCircle; tip: I18n.tr("Information", I18n.rev); onClicked: header.externalInformation ? header.information() : biography.open() }
                    DetailsButton { visible: !!header.record && header.info.kind !== "playlist"; contrasted: header.contrasted }
                    IconButton { visible: !!header.record; round: true; tone: header.contrasted ? "overlay" : "secondary"; glyph: Icons.checkbox; checked: header.selecting; tip: header.selecting ? I18n.tr("Finish selecting", I18n.rev) : I18n.tr("Select tracks", I18n.rev); onClicked: header.selectToggle() }
                    IconButton {
                        id: actions; visible: !!header.record; round: true; tone: header.contrasted ? "overlay" : "secondary"; glyph: Icons.dots; tip: I18n.tr("Album actions", I18n.rev)
                        onClicked: { const at = actions.mapToItem(header, actions.width - Metrics.menuWidth, actions.height + Metrics.gap4); header.context(at.x, at.y) }
                    }
                    MarkButtons { objectName: "recordMarks"; visible: header.cardId !== 0; kind: "album"; contrasted: header.contrasted; key: String(header.cardId) }
                    // The round buttons together, then the copies, as the library's
                    // record page has them. Shown when the record has more than one
                    // copy: `active`, since a child of a hidden loader always reads
                    // `visible` false.
                    Loader { objectName: "recordVersions"; visible: !!item && item.active; active: !!header.record; sourceComponent: Component { AlbumVersionSelect { detail: header.record } } }
                    Loader { visible: item !== null; sourceComponent: header.actionTail }
                }
                // No wider than the column: the tools narrow their search to fit.
                Loader { id: trailingSlot; anchors.right: parent.right; width: item ? Math.min(item.implicitWidth, parent.width) : 0; y: buttonRow.inline ? Math.max(0, (Metrics.pillHeight - height) / 2) : buttons.height + Metrics.gap8; sourceComponent: header.trailing } // derived: centred on the first row of buttons, or under them
            }
        }
    }
    Modal {
        id: biography
        preferredWidth: parent ? Math.min(Metrics.settingsMaxWidth, parent.width - Metrics.modalInsets) : 0
        preferredHeight: biographyContent.implicitHeight + Metrics.modalInsets
        Column {
            id: biographyContent
            width: parent.width; spacing: Metrics.gap12
            Text { id: biographyTitle; width: parent.width; text: header.info.title || ""; textFormat: Text.PlainText; font.pointSize: Type.titleSmall; color: Theme.color.textPrimary }
            Text { width: parent.width; text: TextLinks.render(header.info.description, hoveredLink, color, Theme.color.accentHover); textFormat: Text.RichText; wrapMode: Text.WordWrap; color: Theme.color.textSecondary; font.pointSize: Type.body; onLinkActivated: link => { biography.close(); header.follow(link) } }
            Text { id: attribution; width: parent.width; text: header.info.description_source || header.sourceInfo.name || ""; textFormat: Text.PlainText; font.pointSize: Type.meta; color: Theme.color.textTertiary }
            PillButton { id: closeButton; text: I18n.tr("Close", I18n.rev); onClicked: biography.close() }
        }
    }
}
