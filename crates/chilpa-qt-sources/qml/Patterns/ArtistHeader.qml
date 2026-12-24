import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/TextLinks.js" as TextLinks
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.artwork
import app.chilpa.blacklist
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/artwork/qml/Components"
import "../Components"

// The top of an artist's page, as QBZ lays it out: a round portrait, the
// name, what the artist does, a biography cut at 360 characters with
// "Read more", and a row of round actions: Follow, Radio (and the mix when
// the source makes one), Network, and the rest under three dots.
Item {
    id: header
    property var info: ({})
    property bool local: false
    property bool activeImages: visible
    property bool networkEnabled: true
    property bool networkOpen: false
    // Showing what the listener keeps of the artist in its source.
    property bool inLibrary: false
    // Over a picture, an album header's inks; a light theme keeps its own dark one.
    property bool contrasted: false
    readonly property color ink: contrasted && Theme.dark ? Theme.color.backdropText : Theme.color.textPrimary
    readonly property color quiet: !contrasted ? Theme.color.textSecondary : Theme.dark ? Theme.color.backdropTextMuted : Theme.color.textPrimary
    signal toggleNetwork()
    signal sceneRequested()
    property bool sceneAvailable: false
    // The page's own key: where the artist was hidden from.
    property string pageKey: ""
    readonly property bool blacklisted: Blacklist.artistBlocked(info.title || "", Blacklist.rev + Library.contentRev)
    signal libraryChosen(bool on)
    function showPicture() { lightbox.active = true; lightbox.item.show(portrait.source) }
    function showBiography() { biography.active = true; biography.item.open() }
    readonly property var sourceInfo: (JSON.parse(Sources.snapshot || "{}").panels || []).find(p => p.id === info.plugin) || ({name: info.plugin || ""})
    readonly property var validLinks: (info.links || []).filter(l => /^https?:\/\//.test(l.url || ""))
    // The biography the listener keeps wins over the network's, an empty one too.
    readonly property string kept: ArtistTexts.kept(info.title || "", ArtistTexts.rev)
    readonly property var own: kept === "" ? null : JSON.parse(kept)
    readonly property string bio: own ? own.text : info.description || ""
    // What the listener keeps is plain text; the network's brings its links.
    function drawn(text, hovered, color) { return own ? TextLinks.plain(text) : TextLinks.render(text, hovered, color, Theme.color.accentHover) }
    function editBiography() {
        biographyEditor.active = true
        biographyEditor.item.edit(info.title || "", own ? bio : TextLinks.words(bio), own !== null, own ? own.source : info.description_source || "", own ? own.url : info.description_url || "")
    }
    // At most 360 characters, cut at the last space, with an ellipsis.
    readonly property string bioShort: {
        if (bio.length <= Metrics.bioChars) return bio
        const cut = bio.slice(0, Metrics.bioChars)
        const at = cut.lastIndexOf(" ")
        return (at > 0 ? cut.slice(0, at) : cut) + "…"
    }
    readonly property bool favorite: local ? Ratings.favorite("artist", info.title || "", Ratings.rev) : info.favorite === true
    function follow(link) {
        if (/^(album|playlist):[^:]+/.test(link)) {
            const id = Sources.referenceCard(info.plugin, link)
            if (id) Navigation.go("album", id)
        } else if (/^artist:[^:]+/.test(link)) Navigation.goKey("source", info.plugin + " native:" + link)
        else if (/^label:[^:]+/.test(link)) Navigation.goKey("source", info.plugin + " native:" + link)
        else if (/^https?:\/\//.test(link)) Qt.openUrlExternally(link)
    }
    implicitHeight: Math.max(portrait.height, actions.y + actions.height)

    ArtistPortrait {
        id: portrait
        objectName: "artistPortrait"
        fallbackGlyph: Lucide.imageFallback(header.info.image_fallback || "user-star")
        fallbackFamily: Lucide.font
        width: Math.min(Metrics.artistPortrait, header.width / 3); height: width // derived: room for the text on narrow windows
        radius: width / 2 // derived: a circle
        // A picture the listener chose is shown whole, not cropped to the circle.
        contain: custom.toString() !== ""
        // The picture the listener chose for the artist wins over the one
        // the source or the records bring.
        readonly property url custom: Artwork.artist(header.info.title || "", Artwork.rev)
        chosen: custom.toString() !== "" ? custom : header.info.plugin && header.info.image ? Sources.art(header.info.plugin, header.info.image, Library.remoteArtRev) : ""
        name: header.info.title || ""; mbid: header.info.mbid || ""
        activeImages: header.activeImages
    }
    // As QBZ's portrait: a click shows it whole, a right click its menu.
    HoverHandler { parent: portrait; cursorShape: portrait.ready ? Qt.PointingHandCursor : Qt.ArrowCursor }
    TapHandler { parent: portrait; onTapped: if (portrait.ready) header.showPicture() }
    TapHandler {
        parent: portrait
        acceptedButtons: Qt.RightButton
        onTapped: (point) => {
            const at = portrait.mapToItem(header, point.position.x, point.position.y)
            portraitMenu.active = true
            portraitMenu.item.custom = portrait.custom.toString() !== ""
            portraitMenu.item.showing = portrait.ready
            portraitMenu.item.findable = portrait.findable
            portraitMenu.item.address = /^https?:\/\//.test(header.info.image || "") ? header.info.image : ""
            portraitMenu.item.popupAt(at.x, at.y)
        }
    }
    Loader {
        id: portraitMenu
        active: false
        sourceComponent: Component { CoverMenu {
        objectName: "artistPortraitMenu"
        parent: header
        kind: "artist"
        onPictureAsked: Artwork.chooseArtist(header.info.title || "")
        onFind: portrait.look()
        extras: [{ text: I18n.tr("Edit biography…", I18n.rev), glyph: Icons.pencil, id: "biography" }]
        onExtra: header.editBiography()
        onForget: Artwork.forgetArtist(header.info.title || "")
        onView: header.showPicture()
        onSave: Artwork.saveArtist(header.info.title || "", portrait.source)
        } }
    }
    Loader { id: lightbox; active: false; sourceComponent: Component { CoverLightbox {} } }
    // At the top right, level with the source's name; the name and the
    // roles beside it leave it room.
    readonly property int switchesRoom: switches.visible ? switches.width + Metrics.gap16 : 0
    ArtistSources {
        id: switches
        anchors.right: parent.right
        z: 1
        contrasted: header.contrasted
        source: header.local ? "" : header.info.plugin || ""
        artist: header.info.title || ""
        inLibrary: header.inLibrary
        kept: header.info.kept || 0
        sources: (JSON.parse(Sources.snapshot || "{}").panels || []).filter(p => p.artists === true)
        onLibraryChosen: (on) => header.libraryChosen(on)
    }
    Column {
        id: body
        anchors.left: portrait.right; anchors.leftMargin: Metrics.blockGap; anchors.right: parent.right
        spacing: Metrics.gap8
        Row {
            spacing: Metrics.gap6
            SourceIcon { color: header.quiet; sourceInfo: header.local ? ({chilpa: true}) : ({icon: header.sourceInfo.icon_image || header.sourceInfo.icon || ""}) }
            Text { text: header.local ? "Chilpa" : header.sourceInfo.name || ""; textFormat: Text.PlainText; color: header.quiet; font.pointSize: Type.meta }
        }
        Text { objectName: "artistName"; width: parent.width - header.switchesRoom; text: header.info.title || ""; textFormat: Text.PlainText; wrapMode: Text.Wrap; font.pointSize: Type.display; font.weight: Type.bold; color: header.ink }
        // What the artist does, when the source says: composer, producer...
        Text { width: parent.width - header.switchesRoom; visible: text !== ""; text: (header.info.roles || []).join(" · "); textFormat: Text.PlainText; wrapMode: Text.Wrap; font.pointSize: Type.meta; color: header.quiet }
        Text {
            id: description
            width: parent.width; visible: header.bio !== ""
            text: header.drawn(header.bioShort, hoveredLink, color); textFormat: Text.RichText; wrapMode: Text.WordWrap
            font.pointSize: Type.meta; color: header.quiet
            onLinkActivated: (link) => header.follow(link)
        }
        Text {
            visible: header.bioShort !== header.bio
            text: I18n.tr("Read more", I18n.rev); font.pointSize: Type.meta; color: hover.hovered ? Theme.color.accentHover : header.contrasted ? header.ink : Theme.color.accent
            HoverHandler { id: hover; cursorShape: Qt.PointingHandCursor }
            TapHandler { onTapped: header.showBiography() }
        }
    }
    // Level with the portrait's foot whatever the texts above take, so the
    // actions stay in place from one source of the artist to another.
    Flow {
        id: actions
        objectName: "artistActions"
        anchors.left: body.left; anchors.right: body.right
        y: Math.max(body.height + Metrics.gap8, portrait.height - height)
        spacing: Metrics.gap12
        FavoriteButton {
            clock: Pulse
            objectName: "followAction"; round: true; tone: header.contrasted ? "overlay" : "secondary"; size: Metrics.button32; glyph: header.favorite ? Icons.heartFilled : Icons.heart; filled: header.favorite; checked: header.favorite; heart: true
            enabled: header.local || !!header.info.ref
            busy: !header.local && Sources.favoritePending(header.info.plugin || "", header.info.ref || "", Sources.revision)
            tip: header.favorite ? I18n.tr("Unfollow", I18n.rev) : I18n.tr("Follow", I18n.rev)
            onClicked: header.local ? Ratings.setFavorite("artist", header.info.title || "", !header.favorite)
                : Sources.command("native", header.info.plugin, JSON.stringify({action:"favorite",ref:header.info.ref,on:!header.favorite}))
        }
        IconButton {
            id: radio; objectName: "radioAction"; visible: !!header.info.radio_id || !!header.info.mix_id; round: true; tone: header.contrasted ? "overlay" : "secondary"; size: Metrics.button32
            glyph: Lucide.radio; iconFamily: Lucide.font; tip: I18n.tr("Artist radio", I18n.rev)
            // One source makes a radio and a mix: the button offers both.
            onClicked: { if (header.info.mix_id && header.info.radio_id) { radioMenu.active = true; radioMenu.item.open() } else AlbumActions.play(header.info.radio_id || header.info.mix_id, false) }
            Loader {
                id: radioMenu; active: false
                sourceComponent: Component { Menu {
                parent: radio; y: radio.height + Metrics.gap4
                entries: [{ text: I18n.tr("Artist radio", I18n.rev) }, { text: I18n.tr("Artist mix", I18n.rev) }]
                onChosen: (index) => AlbumActions.play(index === 0 ? header.info.radio_id : header.info.mix_id, false)
                } }
            }
        }
        IconButton {
            objectName: "networkAction"; visible: header.networkEnabled; round: true; tone: header.contrasted ? "overlay" : "secondary"; size: Metrics.button32; glyph: SourceGlyphs.spiderWeb; iconFamily: SourceGlyphs.font; checked: header.networkOpen
            tip: I18n.tr("About & connections", I18n.rev); onClicked: header.toggleNetwork()
        }
        // The scene and the artist's own links share the overflow menu;
        // hiding the artist, or showing it again, comes last.
        IconButton {
            id: more; objectName: "moreAction"; visible: header.sceneAvailable || header.validLinks.length > 0 || (header.info.title || "") !== ""; round: true; tone: header.contrasted ? "overlay" : "secondary"; size: Metrics.button32; glyph: Icons.dots; tip: I18n.tr("More", I18n.rev)
            onClicked: {
                const lead = (header.sceneAvailable ? [{text:I18n.tr("Artists from this scene", I18n.rev), scene:true}] : []).concat(header.validLinks.map(l => ({ text: l.title || l.url, url: l.url })), [{text: I18n.tr("Edit biography…", I18n.rev), glyph: Icons.pencil, biography: true}])
                const hide = {text: header.blacklisted ? I18n.tr("Show artist", I18n.rev) : I18n.tr("Blacklist artist", I18n.rev), glyph: SourceGlyphs.blindEye, family: SourceGlyphs.font, blacklist: true}
                moreMenu.active = true; moreMenu.item.entries = lead.concat(lead.length > 0 ? [{separator: true}] : [], [hide]); moreMenu.item.open()
            }
            Loader {
                id: moreMenu; objectName: "artistMoreMenu"; active: false
                sourceComponent: Component { Menu {
                parent: more; y: more.height + Metrics.gap4
                onChosen: (index) => { if (entries[index].biography) header.editBiography(); else if (entries[index].blacklist) Blacklist.toggleArtist(header.info.title || "", header.pageKey); else if (entries[index].scene) header.sceneRequested(); else { const url = entries[index].url; if (url) Qt.openUrlExternally(url) } }
                } }
            }
        }
    }
    Loader { id: biographyEditor; active: false; sourceComponent: Component { BiographyEditor {} } }
    Loader {
        id: biography
        active: false
        sourceComponent: Component { Modal {
        id: dialog
        objectName: "artistBiography"
        preferredWidth: Math.min(Metrics.settingsMaxWidth, (header.Window.window?.width || header.width) - Metrics.modalInsets)
        preferredHeight: biographyContent.implicitHeight + Metrics.modalInsets
        Column {
            id: biographyContent
            width: parent.width; spacing: Metrics.gap12
            Text { id: biographyTitle; width: parent.width; text: header.info.title || ""; textFormat: Text.PlainText; font.pointSize: Type.titleSmall; color: Theme.color.textPrimary }
            Text { width: parent.width; text: header.drawn(header.bio, hoveredLink, color); textFormat: Text.RichText; wrapMode: Text.WordWrap; color: Theme.color.textSecondary; font.pointSize: Type.body; onLinkActivated: (link) => header.follow(link) }
            Text {
                id: attribution; width: parent.width; textFormat: Text.PlainText; font.pointSize: Type.meta; color: Theme.color.textTertiary
                text: [I18n.tr("Source: {}", I18n.rev).replace("{}", header.own ? header.own.source || I18n.tr("Written by you", I18n.rev) : header.info.description_source || header.sourceInfo.name || ""), !header.own && header.info.bio_updated ? I18n.tr("Updated {}", I18n.rev).replace("{}", header.info.bio_updated) : ""].filter(Boolean).join(" · ")
            }
            PillButton { id: closeButton; text: I18n.tr("Close", I18n.rev); onClicked: dialog.close() }
        }
        } }
    }
}
