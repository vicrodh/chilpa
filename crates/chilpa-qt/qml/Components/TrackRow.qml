import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/TextLinks.js" as TextLinks

TrackRowSlot {
    id: track

    required property int index
    required property int rowKind
    required property int number
    property string position: ""
    required property string title
    required property string artist
    required property string album
    required property string duration
    required property int plays
    required property string quality
    required property int tier
    required property bool playing
    required property bool selected
    required property string headerLabel
    required property string headerMeta
    property string headerGlyph: ""
    property string headerIconFamily: ""
    property bool headerWork: false
    property int headerDepth: 0
    property string headerComposer: ""
    property string headerComposerTarget: ""
    required property url art
    // It cannot play now (ADR-017): dimmed, and the list does not play it.
    required property bool available
    required property double trackId

    property TrackColumns cols
    property bool hovered: false
    // Its artist is under the pointer: a click on it opens the artist.
    property bool artistHovered: false
    property bool albumHovered: false; property string sourceName: ""
    // Who wrote it, quiet after the title; empty when nobody is named.
    property string format: ""
    property string qualityDetail: ""
    property int bitDepth: 0; property int sampleRate: 0
    property string composer: ""
    // What its list says of it, after who is credited.
    property string note: ""
    property bool explicitContent: false
    property bool aiGenerated: false
    property var sourceInfo: ({})
    property bool selectionMode: false
    // The first row of a group in a list whose group names stay at the top.
    property bool groupStart: false
    property bool groupActionsEnabled: false
    property int rating: 0
    property int ratingPreview: 0
    property bool favorite: false
    // The action under the pointer: 1 the heart, 2 the menu, 0 neither.
    property int actionHovered: 0
    // The arrow under the pointer: 1 up, 2 down, 0 neither.
    property int moveHovered: 0

    // A header: a divider (1), one that stands for a record (2), or a line (3).
    header: rowKind !== 0
    canRate: trackId !== 0
    readonly property bool record: rowKind === 2
    // Nothing but the line that closes the work above it.
    readonly property bool headerRule: rowKind === 3
    readonly property bool rich: cols.rich

    width: cols.width
    height: headerRule ? Metrics.rowRule : record ? Metrics.rowRecord : headerWork && headerDepth > 0 ? Metrics.rowGroup : headerWork ? Metrics.rowWork : header ? Metrics.rowGroup : rich ? Metrics.rowRich : Metrics.rowCompact
    readonly property real motionOpacity: available ? 1 : Metrics.disabledOpacity; opacity: motionOpacity // what an arrival fades in to (MotionListView)

    content: Item {
        id: content
        objectName: "trackRowBody"
        readonly property var row: track
        readonly property alias creditedTitle: creditedTitle
        readonly property Text artistLabel: row.rich && !row.cols.sheet ? richArtist : compactArtist
        readonly property alias albumText: albumLabel
        readonly property alias sourceBadge: badge
        readonly property alias end: rowEnd
        readonly property alias ratingStars: rowFacts.ratingStars
        // Names look the same with links or without; the links cost several times the layout,
        // so a row has them only once the pointer asks for one (TrackRowSlot.linked).
        function credited(markup) { return !markup || row.linked ? markup || "" : TextLinks.words(markup) }
        function names(markup, plain, tone) { return !row.credits.links ? plain : row.linked ? TextLinks.render(markup, "", tone, tone) : TextLinks.words(markup) }
        readonly property Item headerComposerLabel: groupHeader.composerLabel
        readonly property Item groupActionArea: groupHeader.actionArea
        function groupActionAt(from, x, y) { return groupHeader.actionAt(from, x, y) }

        Rectangle { objectName: "groupStart"; visible: row.groupStart; width: parent.width; height: Metrics.hairline; color: Theme.color.strokeHairline; z: 1 } // derived: over the row's surface
        // The surface lives under ALL the rows, not inside its own: parented
        // to the view's content at z -1 it is drawn before any row's text, so
        // the surfaces are one batch and the texts of every row merge across
        // rows. Inside the row, a translucent stripe sat between one row's
        // text and the next's in render order, and the scene graph starts a
        // new batch at every such overlap: two rows per batch, ~200 batches
        // and 2-3 ms of recording per frame for a 45-row queue (measured
        // 2026-10-27). It keeps the row's geometry, states and visibility.
        ListRowSurface {
            readonly property bool lifted: !!track.ListView.view
            parent: lifted ? track.ListView.view.contentItem : content
            z: -1
            x: lifted ? track.x : 0
            y: lifted ? track.y : 0
            width: track.width
            height: track.height
            rowIndex: row.number > 0 ? row.number - 1 : row.index
            radius: row.rich ? Metrics.radiusCard : Metrics.radiusRow
            visible: !row.header && track.visible
            hovered: row.hovered; selected: row.selected
            emphasized: row.playing && row.rich
            edge: row.playing && !Prefs.animatedIndicator
        }

        TrackRowHeader { id: groupHeader; row: content.row; actionsEnabled: content.row.groupActionsEnabled }
        Item {
            anchors.fill: parent
            visible: !row.header

            TrackRowLead {
                x: row.cols.moveX
                width: row.cols.move + row.cols.index
                height: parent.height
                gutter: row.cols.move
                stacked: row.rich
                number: row.number
                position: row.position
                showNumber: row.cols.showIndex
                columns: row.cols
                playing: row.playing
                inViewport: row.immediate
                selected: row.selected
                selectionMode: row.selectionMode
                reorder: row.cols.reorder && row.available
                moveHovered: row.moveHovered
            }

            // Only a rich row with covers builds one: a compact row carries no
            // image and no shader at all, and a pooled row keeps what it had.
            Loader {
                active: row.inViewport ? row.cols.art > 0 && row.cols.inView(row.cols.artX, Metrics.artRow) : item !== null
                x: row.cols.artX
                anchors.verticalCenter: parent.verticalCenter
                sourceComponent: ArtTile {
                    width: Metrics.artRow
                    height: Metrics.artRow
                    radius: Metrics.radiusArtSmall
                    source: row.art
                    tint: row.index
                }
            }

            Column {
                x: row.cols.titleX
                width: row.cols.titleW - Metrics.gap12
                anchors.verticalCenter: parent.verticalCenter

                CreditedTitle {
                    id: creditedTitle
                    width: parent.width
                    title: row.title
                    explicitContent: row.explicitContent
                    aiGenerated: row.aiGenerated
                    credit: content.credited(row.credits.featured_html)
                    composer: !Prefs.trackComposers || row.cols.composer > 0 ? "" : row.credits.links ? content.credited(row.credits.composer_html) : row.composer || ""
                    note: row.note
                    richCredits: row.linked; cutCredits: !!row.credits.links
                    titleSize: row.rich ? Type.bodyLarge : Type.row
                    titleWeight: row.rich ? Type.medium : Type.regular
                }
                Text {
                    id: richArtist
                    objectName: "trackPerformingArtistsRich"
                    width: parent.width
                    visible: row.rich && !row.cols.sheet
                    text: !visible ? "" : content.names(row.credits.artist_html, row.artist, color)
                    textFormat: row.linked ? Text.RichText : Text.PlainText
                    // Rich text does not elide: it is cut at its column.
                    clip: !!row.credits.links && contentWidth > width
                    elide: row.credits.links ? Text.ElideNone : Text.ElideRight
                    font.pointSize: Type.meta
                    color: row.artistHovered ? Theme.color.textPrimary : Theme.color.textSecondary
                }
            }

            Text {
                id: compactArtist
                objectName: "trackPerformingArtists"
                x: row.cols.artistX
                width: row.cols.artistW - Metrics.gap12
                visible: width > 0
                anchors.verticalCenter: parent.verticalCenter
                text: !visible ? "" : content.names(row.credits.artist_html, row.artist, color)
                textFormat: row.linked ? Text.RichText : Text.PlainText
                // Rich text does not elide: it is cut at its column.
                clip: !!row.credits.links && contentWidth > width
                elide: row.credits.links ? Text.ElideNone : Text.ElideRight
                font.pointSize: Type.row
                color: Theme.color.textPrimary
            }

            Text {
                id: albumLabel
                x: row.cols.albumX
                width: row.cols.albumW - Metrics.gap12
                visible: width > 0
                anchors.verticalCenter: parent.verticalCenter
                text: row.album
                elide: Text.ElideRight
                font.pointSize: Type.row
                color: row.albumHovered || !row.rich ? Theme.color.textPrimary : Theme.color.textSecondary
            }

            TrackSourceLabel { id: badge; cols: row.cols; name: row.sourceName; sourceInfo: row.sourceInfo; anchors.verticalCenter: parent.verticalCenter }

            TrackRowFacts { id: rowFacts; row: content.row }

            TrackRowEnd {
                id: rowEnd
                x: row.cols.moreX
                height: parent.height
                visible: row.available
                trackId: row.trackId
                favorite: row.favorite
                showFavorite: row.cols.showFavorite
                favoriteWidth: row.cols.favorite
                removeWidth: row.cols.remove
                columns: row.cols
                inViewport: row.immediate
                hovered: row.actionHovered
                rowHovered: row.hovered
            }
        }
    }
}
