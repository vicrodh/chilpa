import QtQuick
import app.chilpa
import app.chilpa.artwork
import app.chilpa.details
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/details/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/Viewport.js" as Viewport
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "qrc:/qt/qml/app/chilpa/motion/covers/qml/Components"

// The head of a record's page (design/06 Album): cover, kind and year,
// title, artist, the line of facts, a row of small chips (genres, label and
// what the page adds) and the buttons, with the page's tools at their right.
Item {
    id: hero

    property AlbumDetailModel detail
    property bool selecting: false
    property bool contrasted: false
    // What the page puts after the label in the row of chips and at the right
    // end of the buttons, and the item it made there.
    property Component chipTail: null
    property Component trailing: null
    readonly property alias trailingItem: trailingSlot.item
    readonly property string label: hero.detail.label || ""
    readonly property color ink: contrasted ? Theme.color.backdropTextMuted : Theme.color.textSecondary

    signal play()
    signal shuffle()
    signal selectToggle()
    signal context(real left, real top)
    signal artwork()
    // A right click on the cover, where the pointer is in the hero.
    signal artworkMenu(real left, real top)
    signal information()
    signal genresRequested()

    // What the page scrolls the head in, if anything, and whether a part of
    // the cover is left in it: one out of view has nothing to move.
    readonly property Flickable viewport: {
        let at = hero.parent
        while (at && !(at instanceof Flickable)) at = at.parent
        return at
    }
    readonly property bool coverInView: {
        if (!viewport) return true
        const top = Viewport.topIn(cover, viewport.contentItem) - viewport.contentY
        return top + cover.height > 0 && top < viewport.height
    }

    implicitHeight: Math.max(cover.height, body.implicitHeight)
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

    ArtTile {
        id: cover
        objectName: "albumCover"
        width: Math.floor(Math.min(Metrics.heroArt, hero.width / 3)); height: width // derived: keep room for the text on narrow windows, on whole pixels
        source: hero.detail.art
        // Drawn below, over what moves too.
        edged: false
        MovingCover {
            objectName: "albumMovingCover"
            anchors.fill: parent
            visible: hero.coverInView
            corners: cover.corners
            album: hero.detail.selectedId
            chosenRev: Artwork.rev
        }
        Edge {}
    }
    HoverHandler { id: coverHover; parent: cover; cursorShape: Qt.PointingHandCursor }
    TapHandler { parent: cover; onTapped: hero.artwork() }
    TapHandler { parent: cover; acceptedButtons: Qt.RightButton; onTapped: (point) => { const at = cover.mapToItem(hero, point.position.x, point.position.y); hero.artworkMenu(at.x, at.y) } }

    Column {
        id: body
        anchors.left: cover.right
        anchors.leftMargin: Metrics.heroGap
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: Metrics.gap6

        Text {
            text: hero.detail.kindLine
            font.pointSize: Type.micro
            font.weight: Type.semibold
            font.letterSpacing: Type.labelTracking
            color: hero.contrasted ? Theme.color.backdropText : Theme.color.textSecondary
            opacity: hero.contrasted ? 0.78 : 1
        }
        AdvisoryTitle {
            width: parent.width
            text: hero.detail.title
            explicitContent: hero.detail.explicitContent
            aiGenerated: hero.detail.aiGenerated
            elide: Text.ElideRight
            font.pointSize: Type.display
            font.weight: Type.bold
            font.letterSpacing: Type.displayTracking
            color: hero.contrasted ? Theme.color.backdropText : Theme.color.textPrimary
        }
        PeopleLine {
            width: parent.width; contrasted: hero.contrasted
            people: JSON.parse(hero.detail.artistInformation || "{}")
            color: hero.contrasted ? Theme.color.backdropText : Theme.color.textPrimary
            onMore: Details.show()
        }
        // Songs and length, then the quality after its icon, then the discs.
        Flow {
            width: parent.width
            spacing: Metrics.gap6
            Text {
                id: facts
                readonly property string quality: hero.detail.quality || ""
                readonly property string joined: [hero.detail.summary, quality ? "" : hero.detail.discs].filter(Boolean).join(" · ")
                visible: text !== ""
                width: Math.min(implicitWidth, parent.width)
                text: joined + (quality && joined ? " ·" : "")
                wrapMode: Text.Wrap
                font.pointSize: Type.meta
                color: hero.ink
            }
            Row {
                visible: facts.quality !== ""
                spacing: Metrics.gap4
                QualityIcon { anchors.verticalCenter: parent.verticalCenter; tier: hero.detail.tier }
                Text { text: [facts.quality, hero.detail.discs].filter(Boolean).join(" · "); font.pointSize: Type.meta; color: hero.ink }
            }
        }
        // A state worth saying: it cannot play, its read failed, it is on its way.
        Text {
            width: parent.width
            visible: text !== ""
            text: hero.detail.info
            wrapMode: Text.Wrap
            font.pointSize: Type.meta
            color: hero.contrasted ? Theme.color.backdropTextMuted : Theme.color.textTertiary
        }
        Flow {
            id: chips
            objectName: "albumChips"
            width: parent.width
            spacing: Metrics.gap6
            visible: genres.shown || hero.label !== "" || !!hero.chipTail
            AlbumGenreLine {
                id: genres
                width: Math.min(naturalWidth, chips.width)
                contrasted: hero.contrasted
                document: JSON.parse(hero.detail.genreLinks || "{}")
                onMoreRequested: hero.genresRequested()
            }
            PillButton {
                objectName: "albumLabel"
                visible: hero.label !== ""
                compact: true
                maximumWidth: chips.width
                glyph: Icons.disc
                text: hero.label
                kind: hero.contrasted ? "backdrop" : "secondary"
                // Chilpa's unified Labels page for this record's label.
                onClicked: Navigation.goKey("labels", JSON.stringify({ kind: "label", name: hero.label }))
            }
            Loader {
                visible: item !== null
                width: item ? Math.min(item.naturalWidth, chips.width) : 0
                sourceComponent: hero.chipTail
            }
        }

        // The page's tools sit at the right end of the buttons' first row while
        // it has room for them, else on a line of their own under the buttons.
        Item {
            id: buttonRow
            readonly property bool inline: !trailingSlot.item || hero.firstRow(actions, width) + Metrics.gap16 + trailingSlot.width <= width
            width: parent.width
            height: inline ? Math.max(actions.height, trailingSlot.height) : actions.height + Metrics.gap8 + trailingSlot.height
            Flow {
                id: actions
                width: parent.width - (buttonRow.inline && trailingSlot.item ? trailingSlot.width + Metrics.gap16 : 0)
                spacing: Metrics.gap8
                PillButton {
                    objectName: "albumPlay"
                    kind: "primary"
                    glyph: Icons.playerPlayFilled
                    filled: true
                    text: I18n.tr("Play", I18n.rev)
                    onClicked: hero.play()
                }
                PillButton {
                    objectName: "albumShuffle"
                    kind: hero.contrasted ? "backdrop" : "secondary"
                    glyph: Icons.arrowsShuffle
                    text: I18n.tr("Shuffle", I18n.rev)
                    onClicked: hero.shuffle()
                }
                IconButton { objectName: "albumInformation"; glyph: Icons.infoCircle; round: true; tone: hero.contrasted ? "overlay" : "secondary"; tip: I18n.tr("Information", I18n.rev); onClicked: hero.information() }
                DetailsButton { contrasted: hero.contrasted }
                MarkButtons {
                    kind: "album"
                    key: hero.detail.selectedId !== 0 ? hero.detail.selectedId.toString() : ""
                    contrasted: hero.contrasted
                }
                IconButton {
                    round: true
                    glyph: Icons.checkbox
                    checked: hero.selecting
                    tone: hero.contrasted ? "overlay" : hero.selecting ? "accent" : "secondary"
                    tip: hero.selecting ? I18n.tr("Finish selecting", I18n.rev)
                                        : I18n.tr("Select tracks", I18n.rev)
                    onClicked: hero.selectToggle()
                }
                IconButton {
                    id: contextButton
                    round: true
                    glyph: Icons.dots
                    tone: hero.contrasted ? "overlay" : "secondary"
                    tip: I18n.tr("Album actions", I18n.rev)
                    onClicked: {
                        const at = contextButton.mapToItem(hero, contextButton.width - Metrics.menuWidth,
                                                           contextButton.height + Metrics.gap4)
                        hero.context(at.x, at.y)
                    }
                }
                AlbumVersionSelect {
                    detail: hero.detail
                }
            }
            // No wider than the column: the tools narrow their search to fit.
            Loader {
                id: trailingSlot
                anchors.right: parent.right
                width: item ? Math.min(item.implicitWidth, parent.width) : 0
                y: buttonRow.inline ? Math.max(0, (Metrics.pillHeight - height) / 2) : actions.height + Metrics.gap8 // derived: centred on the first row of buttons, or under them
                sourceComponent: hero.trailing
            }
        }
    }
}
