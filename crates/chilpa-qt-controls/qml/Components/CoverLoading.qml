import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The veil over the player's cover while a track asked for is on its way,
// with the spinner at half the cover (QBZ's SongCard.qml, its fetch overlay).
// With no track shown yet there is no cover to veil: the ring on Play says it.
Rectangle {
    id: veil
    objectName: "coverLoading"
    visible: Player.loading && Player.path !== ""
    color: Theme.color.artScrim

    BusyMark {
        anchors.centerIn: parent
        clock: Pulse
        glyph: Icons.loader2
        size: Math.round(veil.width / 2) // derived: half the cover, as in QBZ
        color: Theme.color.accent
    }
}
