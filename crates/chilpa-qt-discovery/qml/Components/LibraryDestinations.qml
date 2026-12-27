import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

// The library's own destinations, in the order and with the visibility the
// facade keeps (Settings > Navigation). `layout` is its normalized string:
// ids by comma, a leading "-" on one that is off. Empty means the
// default: every entry, with the playlists' page off.
// An entry with `when` is drawn only while `extra[when]` holds: AI Lists,
// while its plugin runs. Settings lists it either way. One that is not
// `there` is on no list at all.
QtObject {
    property string layout: Prefs.sidebar
    property var extra: ({})
    readonly property var all: [
        { screen: "home", glyph: Icons.home, text: I18n.tr("Home", I18n.rev) },
        { screen: "library", glyph: Icons.columns3, text: I18n.tr("Library", I18n.rev) },
        { screen: "artists", glyph: SourceGlyphs.musicArtist, family: SourceGlyphs.font, text: I18n.tr("Artists", I18n.rev) },
        { screen: "albums", glyph: Icons.disc, text: I18n.tr("Albums", I18n.rev) },
        { screen: "tracks", glyph: Icons.music, text: I18n.tr("Tracks", I18n.rev) },
        { screen: "playlistManager", glyph: Icons.playlist, text: I18n.tr("Playlists", I18n.rev), on: false },
        { screen: "collections", glyph: Icons.stack2, text: I18n.tr("Collections", I18n.rev), there: Prefs.collectionsOn },
        { screen: "labels", glyph: Icons.building, text: I18n.tr("Labels", I18n.rev) },
        { screen: "genres", glyph: SourceGlyphs.genresTree, family: SourceGlyphs.font, text: I18n.tr("Genres", I18n.rev) },
        { screen: "moods", glyph: Icons.waveSine, text: I18n.tr("Moods", I18n.rev), there: Prefs.moodsOn },
        { screen: "tags", glyph: Icons.tag, text: I18n.tr("Tags", I18n.rev) },
        { screen: "slopLists", glyph: Lucide.botMessageSquare, family: Lucide.font, text: I18n.tr("AI Lists", I18n.rev), when: "slopLists" },
        { screen: "composers", glyph: SourceGlyphs.composers, family: SourceGlyphs.font, text: I18n.tr("Composers", I18n.rev) },
        { screen: "compositions", glyph: SourceGlyphs.compositions, family: SourceGlyphs.font, text: I18n.tr("Compositions", I18n.rev) },
        { screen: "folders", glyph: Icons.folder, text: I18n.tr("Folders", I18n.rev) },
        { screen: "openMedia", glyph: Icons.folderOpen, text: I18n.tr("Open media", I18n.rev) },
        { screen: "deviceSync", glyph: Icons.deviceMobile, text: I18n.tr("Devices", I18n.rev) }
    ].filter(entry => entry.there !== false)
    // Every entry once, in the layout's order, each with whether it is on.
    readonly property var choices: layout === "" ? all.map(entry => Object.assign({ on: true }, entry))
        : layout.split(",").map(id => ({ id: id.replace(/^-/, ""), on: !id.startsWith("-") }))
            .map(item => Object.assign({}, all.find(entry => entry.screen === item.id) || {}, { on: item.on }))
            .filter(entry => entry.screen !== undefined)
    // The playlists' page, and whether it is among the entries.
    readonly property var playlists: all.find(entry => entry.screen === "playlistManager")
    readonly property bool playlistsShown: choices.some(entry => entry.on && entry.screen === "playlistManager")
    readonly property var entries: choices.filter(entry => entry.on && (entry.when === undefined || extra[entry.when] === true))
}
