import QtQuick
import app.chilpa.kit
import app.chilpa.artwork
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// The logo of a record label, or the glyph of one while there is none: the
// one the listener chose, else the one found, unless they took it away. The
// picture comes three wide by two high, on a ground of its own.
ArtistPortrait {
    objectName: "labelLogo"
    label: true
    chosen: Artwork.label(name, Artwork.rev)
    removed: Artwork.labelRemoved(name, Artwork.rev)
    implicitHeight: Math.round(width * 2 / 3) // derived: the shape of the picture
    radius: Metrics.radiusControl
    fallbackGlyph: Icons.building
    Accessible.ignored: true
}
