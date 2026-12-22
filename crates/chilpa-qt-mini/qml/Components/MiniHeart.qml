import QtQuick
import app.chilpa
import app.chilpa.player
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../Primitives"

// The heart of what plays, at the scale of the footer that mounts it. It
// turns while a source takes its time to answer.
TransportButton {
    objectName: "miniHeart"
    glyph: active ? Icons.heartFilled : Icons.heart
    filled: active
    active: Ratings.favorite("track", PlayingMark.key, Ratings.rev)
    activeColor: Theme.color.favorite
    able: PlayingMark.key !== "0" && Ratings.markable("track", PlayingMark.key, Ratings.rev)
    busy: Ratings.pending("track", PlayingMark.key, Ratings.rev)
    clock: Pulse
    onClicked: Ratings.setFavorite("track", PlayingMark.key, !active)
}
