pragma Singleton
import QtQuick

// The blacklist's own values, QBZ 2.1.2's where the kit has no token of the
// same size: views/BlacklistManagerView.qml, rows/BlacklistRow.qml,
// controls/QbzEmptyState.qml and ArtistView.qml's hidden-artist banner.
QtObject {
    // The row of controls, its two chips and the search field.
    readonly property int controls: 34
    readonly property int field: 280
    readonly property int toggleGlyph: 18
    readonly property int clearGlyph: 16
    // The page's head and the empty states.
    readonly property int heading: 24
    readonly property int emptyGlyph: 48
    readonly property real emptyFaded: 0.3
    readonly property int spinner: 32
    // A row: its height, the album's cover, the round lead of an artist or
    // a genre, the eye inside it, and the remove button with its x.
    readonly property int row: 64
    readonly property int cover: 48
    readonly property int portrait: 44
    readonly property int lead: 20
    readonly property int remove: 36
    readonly property int removeGlyph: 18
    // The amber banner and the red of what removes: the status color under
    // these shares of its strength.
    readonly property int bannerGlyph: 16
    readonly property real amberFill: 0.1
    readonly property real amberEdge: 0.3
    readonly property real dangerFill: 0.15
}
