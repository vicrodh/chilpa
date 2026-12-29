import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import app.chilpa.discovery
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

Button {
    id: card
    property var entry: ({})
    property string detail: ""
    // A line of its own above the detail: a composer's years and period.
    property string about: ""
    property bool activeImages: true
    signal openAlbum(int album)
    // A right click, or the menu key, on a composer or a genre: where its menu opens.
    signal menuRequested(real x, real y)
    readonly property url picture: personCard && portrait.item && portrait.item.ready ? portrait.item.source : ""
    readonly property var person: personCard ? portrait.item : null
    readonly property bool recording: entry.kind === "recording"
    readonly property bool genre: entry.kind === "genre"
    readonly property bool label: entry.kind === "label"
    readonly property bool composer: entry.kind === "composer"
    readonly property bool personCard: composer || ["conductor", "ensemble", "soloist"].includes(entry.kind)
    // A genre without an image is a flat tile in a color of its own name.
    readonly property int tint: Array.from(entry.name || "").reduce((sum, letter) => (sum * 31 + letter.charCodeAt(0)) % 65521, 0) // derived: a stable hash
    function initials() { return (entry.name || "").split(/\s+/).filter(Boolean).slice(0, 2).map(word => word[0]).join("").toUpperCase() }
    implicitHeight: genre || personCard ? Metrics.sceneCardHeight : Metrics.discoveryEntryHeight
    padding: genre || personCard ? 0 : Metrics.gap16
    hoverEnabled: true
    Accessible.name: entry.name || ""
    Accessible.description: [about, detail].filter(Boolean).join(" · ")
    Keys.onReturnPressed: clicked()
    Keys.onEnterPressed: clicked()
    Keys.onMenuPressed: if (personCard || genre) menuRequested(width / 2, height / 2) // derived: the card's centre
    TapHandler { acceptedButtons: Qt.RightButton; enabled: card.personCard || card.genre; onTapped: point => card.menuRequested(point.position.x, point.position.y) }
    background: Rectangle {
        radius: Metrics.radiusCard
        color: card.down ? Theme.color.stateSelected : card.hovered ? Theme.color.stateHover : Theme.color.surfacePanel
        Edge {}
        FocusRing { visible: card.activeFocus }
    }
    contentItem: Item {
        Loader {
            id: portrait
            width: Math.min(parent.width - Metrics.gap24, parent.height - Metrics.cardTextHeight - Metrics.cardTextGap - (card.composer ? Metrics.gap20 : 0))
            height: width; anchors.top: parent.top; anchors.topMargin: Metrics.gap12; anchors.horizontalCenter: parent.horizontalCenter
            active: card.genre || card.personCard
            visible: active
            sourceComponent: card.genre ? genrePortrait : composerPortrait
        }
        Component {
            id: genrePortrait
            ArtTile {
                id: genreArt
                objectName: "discoveryGenrePortrait"
                radius: width / 2 // derived: the artist card's circular image
                tint: card.tint
                source: !card.activeImages ? "" : card.entry.portrait || defaultArt.source
                GenreArtModel {
                    id: defaultArt
                    objectName: "discoveryGenreDefaultArt"
                    key: card.entry.art?.key || ""
                    active: card.activeImages && !card.entry.portrait
                }
                Text {
                    anchors.fill: parent; anchors.margins: parent.width / 6 // derived: inside the circle
                    visible: !genreArt.ready
                    text: card.entry.name || ""; textFormat: Text.PlainText
                    horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
                    wrapMode: Text.WrapAtWordBoundaryOrAnywhere; maximumLineCount: 3; elide: Text.ElideRight
                    font.pointSize: Type.section; font.weight: Type.semibold; color: Theme.color.textPrimary
                }
                HoverHandler {
                    onHoveredChanged: hovered && card.entry.art?.key && !card.entry.portrait && genreArt.ready
                        ? TipState.show([card.entry.art.credit,card.entry.art.license,card.entry.art.licenseUrl,card.entry.art.page].filter(Boolean).join("\n"), genreArt) : TipState.hide(genreArt)
                }
                onSourceChanged: if (source.toString() === "") TipState.hide(genreArt)
                Component.onDestruction: TipState.hide(genreArt)
            }
        }
        Component {
            id: composerPortrait
            ArtistPortrait {
                id: composerArt
                radius: width / 2 // derived: a circular portrait
                chosen: card.entry.portrait || ""; name: card.entry.name || ""
                activeImages: card.activeImages
                Text { anchors.centerIn: parent; visible: !composerArt.ready; text: card.initials(); color: Theme.color.textSecondary; font.pointSize: Type.section }
            }
        }
        Column {
            anchors.left: parent.left; anchors.right: parent.right; anchors.top: portrait.bottom
            anchors.topMargin: Metrics.cardTextGap; anchors.margins: Metrics.gap8
            visible: card.genre || card.personCard; spacing: Metrics.gap4
            Text { width: parent.width; horizontalAlignment: Text.AlignHCenter; text: card.entry.name || ""; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; font.weight: Type.semibold; color: Theme.color.textPrimary }
            Text { objectName: "discoveryEntryAbout"; visible: text !== ""; width: parent.width; horizontalAlignment: Text.AlignHCenter; text: card.about; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.meta; color: Theme.color.textSecondary }
            Text { objectName: "discoveryEntryDetail"; width: parent.width; horizontalAlignment: Text.AlignHCenter; text: card.detail; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.meta; color: Theme.color.textSecondary }
        }
        Icon {
            id: icon
            objectName: "entryGlyph"
            anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter
            glyph: card.entry.kind === "genre" ? Icons.hierarchy2 : card.entry.kind === "composer" ? Icons.pencil : card.entry.kind === "conductor" ? Icons.user : card.recording ? Icons.disc : Icons.music
            size: Metrics.iconMd; color: Theme.color.accent
            visible: !card.genre && !card.personCard && !card.label
        }
        Loader {
            id: logo
            active: card.label
            visible: active
            anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter
            width: Metrics.discoveryLogoWidth
            sourceComponent: labelLogo
        }
        Component {
            id: labelLogo
            LabelLogo { name: card.entry.name || ""; activeImages: card.activeImages }
        }
        Column {
            anchors.left: card.label ? logo.right : icon.right; anchors.leftMargin: Metrics.gap12
            anchors.right: arrow.left; anchors.rightMargin: Metrics.gap8
            anchors.verticalCenter: parent.verticalCenter
            spacing: Metrics.gap4
            visible: !card.genre && !card.personCard
            Text { width: parent.width; text: card.entry.name || ""; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.body; font.weight: Type.semibold; color: Theme.color.textPrimary }
            Text { width: parent.width; text: card.detail; textFormat: Text.PlainText; elide: Text.ElideRight; font.pointSize: Type.meta; color: Theme.color.textSecondary }
        }
        Icon { id: arrow; visible: !card.genre && !card.personCard; anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter; glyph: Icons.chevronRight; size: Metrics.iconSm; color: Theme.color.textTertiary }
    }
}
