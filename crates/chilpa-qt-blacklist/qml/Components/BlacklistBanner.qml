import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.blacklist
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// The amber banner, as QBZ draws it. On an artist's or a genre's page it
// says the page is hidden and shows it again (ArtistView.qml, hiddenBanner):
// the closed eye, the words and the button, in a row padded by 12 and
// spaced by 10. In the manager it says the hiding is off
// (controls/WarningBanner.qml): the warning's own color, a title's weight,
// at the top of its padding. It shows itself only while it has something to
// say; `preview` shows it anyway, for the Gallery.
Item {
    id: banner
    // "artist" or "genre": what the page is; "notice": the switch is off.
    property string kind: "artist"
    // The artist's name or the genre's route key, and the page the artist
    // was hidden from.
    property string key: ""
    property string origin: ""
    property bool preview: false
    readonly property bool notice: kind === "notice"
    readonly property bool hidden: notice || key !== "" && (kind === "artist" ? Blacklist.artistBlocked(key, Blacklist.rev + Library.contentRev)
        : (JSON.parse(Blacklist.genre(key, Blacklist.rev + Library.contentRev) || "{}").blocked === true))

    visible: preview || hidden
    implicitHeight: Metrics.gap24 + Math.max(BlacklistTheme.bannerGlyph, copy.implicitHeight, notice ? 0 : Metrics.button28) // derived: 12 of padding above and below

    Rectangle {
        anchors.fill: parent
        radius: Metrics.radiusCard
        color: Theme.color.statusWarning
        opacity: BlacklistTheme.amberFill
    }
    Rectangle {
        anchors.fill: parent
        radius: Metrics.radiusCard
        color: "transparent"
        border.width: 1
        border.color: Theme.color.statusWarning
        opacity: BlacklistTheme.amberEdge
    }
    Icon {
        id: mark
        x: Metrics.gap12
        y: banner.notice ? Metrics.gap12 : (banner.height - height) / 2 // derived: centred, or at the top of the padding
        glyph: banner.notice ? Icons.infoCircle : SourceGlyphs.blindEye
        iconFamily: banner.notice ? "" : SourceGlyphs.font
        size: BlacklistTheme.bannerGlyph
        color: Theme.color.statusWarning
    }
    Text {
        id: copy
        objectName: "blacklistBannerText"
        anchors.left: mark.right
        anchors.leftMargin: Metrics.gap10
        anchors.right: banner.notice ? parent.right : show.left
        anchors.rightMargin: banner.notice ? Metrics.gap12 : Metrics.gap10
        y: banner.notice ? Metrics.gap12 : (banner.height - height) / 2 // derived: centred, or at the top of the padding
        text: banner.notice ? I18n.tr("Blacklist filtering is disabled. Blacklisted artists are shown everywhere until you re-enable it.", I18n.rev)
            : banner.kind === "genre" ? I18n.tr("This genre is hidden from discovery", I18n.rev)
            : I18n.tr("This artist is hidden from discovery", I18n.rev)
        textFormat: Text.PlainText
        wrapMode: Text.WordWrap
        font.pointSize: Type.body
        font.weight: banner.notice ? Type.semibold : Type.regular
        color: banner.notice ? Theme.color.statusWarning : Theme.color.textSecondary
    }
    Item {
        id: show
        objectName: "blacklistBannerShow"
        visible: !banner.notice
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap12
        anchors.verticalCenter: parent.verticalCenter
        width: visible ? label.implicitWidth + Metrics.gap20 : 0 // derived: 10 of padding at each side
        height: Metrics.button28
        Rectangle {
            anchors.fill: parent
            radius: Metrics.radiusItem
            color: Theme.color.surfaceRaised
            visible: area.containsMouse
        }
        Text {
            id: label
            anchors.centerIn: parent
            text: banner.kind === "genre" ? I18n.tr("Show genre", I18n.rev) : I18n.tr("Show artist", I18n.rev)
            textFormat: Text.PlainText
            font.pointSize: Type.body
            font.weight: Type.semibold
            color: area.containsMouse ? Theme.color.accentHover : Theme.color.accent
        }
        MouseArea {
            id: area
            anchors.fill: parent
            hoverEnabled: true
            cursorShape: Qt.PointingHandCursor
            onClicked: banner.kind === "genre" ? Blacklist.toggleGenre(banner.key) : Blacklist.toggleArtist(banner.key, banner.origin)
        }
    }
}
