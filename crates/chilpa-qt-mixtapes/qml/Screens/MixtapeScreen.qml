import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/LocalPaths.js" as LocalPaths
import "qrc:/qt/qml/app/chilpa/playlists/qml/Patterns"
import "../Components"

// One collection: what it is and what it holds, read when the page opens and
// when it changes. Nothing on the network is asked for it.
Item {
    id: page
    clip: true
    readonly property var scrollView: null

    // Its own route's, not the window's: while it leaves, the window is
    // already somewhere else.
    property int mixtapeId: parent?.routeId || 0
    property int visit: -1
    readonly property var said: Mixtapes.shown === mixtapeId ? JSON.parse(Mixtapes.page || "{}") : ({})
    readonly property bool read: (said.id || 0) > 0
    readonly property var covers: (said.cover ? [said.cover] : said.covers || []).map(path => LocalPaths.toUrl(path))

    property bool made: false
    function arrive() { if (made && mixtapeId !== 0) visit = Mixtapes.open(mixtapeId) }
    Component.onCompleted: { made = true; arrive() }
    Component.onDestruction: Mixtapes.leave(visit)
    onMixtapeIdChanged: arrive()

    PlaylistHeader {
        id: hero
        objectName: "mixtapeHero"
        visible: page.read
        x: Metrics.contentX; y: Metrics.contentTop
        width: page.width - Metrics.contentHorizontalMargins
        name: page.said.name || ""
        sourceName: I18n.tr("Collection", I18n.rev)
        covers: page.covers
        meta: page.said.counted || ""
        description: page.said.description || ""
        canPlay: (page.said.count || 0) > 0
        onPlay: Mixtapes.use(page.mixtapeId, "[]", "play")
        onShuffle: Mixtapes.use(page.mixtapeId, "[]", "shuffle")
        onContext: (left, top) => { const at = hero.mapToItem(page, left, top); actions.show(page.said, at.x, at.y) }
    }
    Text {
        objectName: "mixtapeUnread"
        visible: (page.said.error || "") !== ""
        x: hero.x; y: hero.y; width: hero.width
        text: page.said.error || ""
        textFormat: Text.PlainText
        wrapMode: Text.WordWrap
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
    MixtapeMenu { id: actions }
}
