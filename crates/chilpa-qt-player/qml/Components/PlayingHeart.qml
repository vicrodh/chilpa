import QtQuick
import app.chilpa
import app.chilpa.player
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// The heart of what plays, in the player's bar. It keeps its place when what
// plays cannot be marked, so the bar does not move from track to track, and
// it turns while a source takes its time to answer.
FavoriteButton {
    id: heart
    readonly property bool favorite: Ratings.favorite("track", PlayingMark.key, Ratings.rev)
    objectName: "playerHeart"
    clock: Pulse
    enabled: PlayingMark.key !== "0" && Ratings.markable("track", PlayingMark.key, Ratings.rev)
    glyph: favorite ? Icons.heartFilled : Icons.heart
    filled: favorite
    checked: favorite
    busy: Ratings.pending("track", PlayingMark.key, Ratings.rev)
    tip: favorite ? I18n.tr("Remove from favorites", I18n.rev) : I18n.tr("Add to favorites", I18n.rev)
    onClicked: Ratings.setFavorite("track", PlayingMark.key, !favorite)
}
