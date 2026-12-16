import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Theme"
import "../Components"
import "../Patterns"

// The blacklist's pieces with made-up entries: the head on and off, the
// three kinds of row, the empty states, the two chips, the banners and the
// genre's More.
TitledFlow {
    id: gallery
    title: "Blacklist"
    readonly property real day: 1765756800

    BlacklistHead { width: Metrics.settingsMaxWidth; count: 3 }
    BlacklistHead { width: Metrics.settingsMaxWidth; tab: 2; filtering: false; count: 0 }
    BlacklistRow { width: Metrics.settingsMaxWidth; arm: "artist"; row: ({ key: "a", name: "An artist", added_at: gallery.day }) }
    BlacklistRow { width: Metrics.settingsMaxWidth; arm: "album"; row: ({ key: "1", name: "A record", artist: "Its artist", added_at: gallery.day }) }
    BlacklistRow { width: Metrics.settingsMaxWidth; arm: "genre"; row: ({ key: "genre:jazz", name: "Jazz", added_at: gallery.day, subgenres: 4 }) }
    BlacklistEmpty { glyph: SourceGlyphs.blindEye; glyphFamily: SourceGlyphs.font; title: "No blocked genres"; detail: "To block a genre, open its menu and choose Block this genre." }
    Row {
        spacing: Metrics.gap12
        BlacklistChip { glyph: Icons.eye; text: "Enabled"; tint: Theme.color.accent; ink: tint }
        BlacklistChip { glyph: Icons.trash; text: "Clear All"; tint: Theme.color.favorite; ink: Theme.color.statusNegative; danger: true }
        GenreBlockButton { genre: "genre:jazz" }
        // Closed until a genre asks for it; the button above opens one.
        GenreBlockMenu { width: 1; height: 1 }
    }
    BlacklistBanner { width: Metrics.settingsMaxWidth; kind: "artist"; preview: true }
    BlacklistBanner { width: Metrics.settingsMaxWidth; kind: "genre"; preview: true }
    BlacklistBanner { width: Metrics.settingsMaxWidth; kind: "notice" }
    BlacklistBody { width: Metrics.settingsMaxWidth; height: BlacklistTheme.row * 3; branch: 1 } // derived: room for three rows
}
