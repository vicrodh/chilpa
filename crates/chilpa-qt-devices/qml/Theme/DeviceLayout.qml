pragma Singleton
import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"

QtObject {
    readonly property int selectWidth: Metrics.deviceSelectWidth
    readonly property int rowHeight: Metrics.deviceRowHeight
    readonly property int sizeWidth: Metrics.deviceSizeWidth
    readonly property int tableHeader: Metrics.deviceTableHeader
    readonly property int detailHeight: Metrics.deviceDetailHeight
    readonly property int noticeHeight: Metrics.deviceNoticeHeight
    readonly property int galleryHeight: Metrics.deviceGalleryHeight
    readonly property int artWidth: Metrics.deviceArtWidth
    readonly property int artHeight: Metrics.deviceArtHeight
    readonly property int artCompactWidth: Metrics.deviceArtCompactWidth
    readonly property int artCompactHeight: Metrics.deviceArtCompactHeight
    // A folded narrow pane's drawing: the compact one, scaled again by the step from the whole one.
    readonly property int artFoldedWidth: Math.round(artCompactWidth * artCompactWidth / artWidth) // derived: 90 of 120, again
    readonly property int artFoldedHeight: Math.round(artCompactHeight * artCompactHeight / artHeight) // derived: 126 of 168, again
    readonly property int tileWidth: Metrics.deviceTileWidth
    readonly property int tileText: Metrics.deviceTileText
    readonly property int bar: Metrics.deviceBar
    readonly property int swatch: Metrics.deviceSwatch
    readonly property int listArt: Metrics.deviceListArt
    readonly property int lineHeight: Metrics.deviceLineHeight
    readonly property real stackedLineHeight: lineHeight * 3 / 2 // derived: a change that takes two lines
    readonly property int stepMark: Metrics.deviceStepMark
    readonly property int actionColumn: Metrics.deviceActionColumn
    readonly property int originColumn: Metrics.deviceOriginColumn
    readonly property int searchWidth: Metrics.deviceSearchWidth
    readonly property int capacityWidth: Metrics.deviceCapacityWidth
    readonly property int narrowWidth: Metrics.deviceNarrowWidth
    readonly property real tintOpacity: Metrics.deviceTintOpacity
    // The glyph a card or a row wears without a cover, by the facade's kind.
    function glyph(kind) {
        return ({ album: Icons.disc, tracks: Icons.disc, artist: Icons.user, song: Icons.music, playlist: Icons.playlist,
            query: Icons.filter, episode: Icons.microphone2, folder: Icons.folder, picture: Icons.photo })[kind] || Icons.square
    }
}
