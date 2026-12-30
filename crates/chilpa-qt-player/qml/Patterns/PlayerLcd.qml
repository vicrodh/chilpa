import QtQuick
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import app.chilpa.controls
import app.chilpa.immersive
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme/PlayingRoutes.js" as PlayingRoutes
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/controls/qml/Components" as AudioParts
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../Components"

// The player's "LCD": cover, times, title with its quality, who and from
// what, and the progress along its lower edge, which seeks.
Rectangle {
    id: lcd

    property bool showTimes: true
    // The bar standing tall with the waveform: the times go beside it,
    // not here (the owner, 2026-10-09).
    property bool tall: false
    readonly property bool qualityHovered: indicator.hovered
    readonly property var castState: visible ? JSON.parse(Cast.snapshot || "{}") : ({})
    // The key of the page of what plays, when it is an entry of a source.
    readonly property string parentSource: visible ? JSON.parse(Sources.snapshot || "{}").playing_parent || "" : ""
    readonly property string onAir: visible ? JSON.parse(Sources.snapshot || "{}").onAir || "" : ""

    Connections {
        target: Player
        function onPathChanged() { Sources.refresh() }
    }

    height: Metrics.lcdHeight
    radius: Metrics.radiusLcd
    color: Theme.color.surfaceLcd

    TurningCover {
        id: cover
        objectName: "playerCover"
        anchors.left: parent.left
        anchors.leftMargin: Metrics.gap4
        anchors.verticalCenter: parent.verticalCenter
        width: Metrics.lcdArt
        height: Metrics.lcdArt
        radius: Metrics.radiusArtSmall
        back: Player.steppedBack === true
        source: lcd.visible ? Player.art : ""
        // Hovered, it grows into a 400 preview; clicked, the immersive view
        // opens on Now Playing (the owner, 2026-10-09).
        HoverHandler { id: coverHover; cursorShape: Player.path !== "" ? Qt.PointingHandCursor : Qt.ArrowCursor }
        TapHandler { enabled: Player.path !== ""; onTapped: Immersive.openView(1, 0, 4) }
    }
    AudioParts.CoverLoading { anchors.fill: cover; radius: cover.radius }
    ArtPreview {
        objectName: "playerCoverPreview"
        target: cover
        source: Player.art
        shown: coverHover.hovered && Player.path !== ""
    }

    Text {
        id: elapsed
        anchors.left: cover.right
        anchors.leftMargin: Metrics.gap12
        anchors.verticalCenter: parent.verticalCenter
        visible: lcd.showTimes && !lcd.tall && Player.playing
        text: visible ? Player.elapsed : ""
        font.pointSize: Type.micro
        font.features: { "tnum": 1 }
        color: Theme.color.textTertiary
    }

    Text {
        id: remaining
        anchors.right: parent.right
        anchors.rightMargin: Metrics.gap12
        anchors.verticalCenter: parent.verticalCenter
        visible: lcd.showTimes && !lcd.tall && Player.playing && !Player.live
        text: visible ? Player.remaining : ""
        font.pointSize: Type.micro
        font.features: { "tnum": 1 }
        color: Theme.color.textTertiary
    }

    TurningTrack {
        id: labels
        key: Player.path
        back: Player.steppedBack === true
        contextHeight: context.height
        originSize: origin.iconSize
        playing: ({ title: Player.title, artist: Player.artist, album: Player.album, aiGenerated: Player.aiGenerated === true, origin: Player.origin !== "",
            glyph: indicator.visible ? indicator.glyph : "", glyphFamily: indicator.iconFamily, glyphSize: indicator.size, glyphColor: indicator.color })
        // The seek hit area overlaps the lower text edge; links keep priority.
        z: 1
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        anchors.left: elapsed.visible ? elapsed.right : cover.right
        anchors.leftMargin: Metrics.gap12
        anchors.right: remaining.visible ? remaining.left : parent.right
        anchors.rightMargin: Metrics.gap12

        Row {
            anchors.horizontalCenter: parent.horizontalCenter
            spacing: Metrics.gap6

            AdvisoryTitle {
                width: Math.min(implicitWidth, Math.max(0, labels.width - (indicator.visible ? indicator.width + Metrics.gap6 : 0))) // derived: reserve the quality icon inside the text area
                text: Player.title
                aiGenerated: Player.aiGenerated === true
                elide: Text.ElideRight
                font.pointSize: Type.row
                font.weight: Type.medium
                color: Theme.color.textPrimary
                AudioParts.TrackInfoLink {}
            }

            AudioParts.AudioQualityGlyph {
                id: indicator
                objectName: "playbackIndicator"
                anchors.verticalCenter: parent.verticalCenter
                tier: Player.qualityTier
                glyph: Cast.active ? (lcd.castState.icon === "dlna" ? SourceGlyphs.dlna : SourceGlyphs.castAudio) : Icons.waveSquare
                iconFamily: Cast.active ? SourceGlyphs.font : ""
                color: Cast.active ? Theme.color.casting : tierColor
                visible: Cast.active || tier > 0
            }
        }

        Item {
            id: context
            width: parent.width
            height: Math.max(artist.implicitHeight, album.implicitHeight)
            readonly property real textWidth: Math.max(0, width - (origin.visible ? origin.width + Metrics.gap6 : 0))

            Row {
                anchors.centerIn: parent
                height: parent.height
                spacing: Metrics.gap6

                IconButton {
                    id: origin
                    objectName: "playerOrigin"
                    visible: Player.origin !== ""
                    size: Metrics.button26
                    anchors.verticalCenter: parent.verticalCenter
                    glyph: Icons.stack2
                    tip: I18n.tr("Go to source", I18n.rev)
                    onClicked: PlayingRoutes.openSource(Navigation, Visit, Player.origin)
                }

                CreditLine {
                    id: artist
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "playerArtist"
                    width: Player.album === "" ? Math.min(implicitWidth, context.textWidth) : Math.min(implicitWidth, (context.textWidth - separator.implicitWidth - Metrics.gap12) / 2) // derived: share the available context row
                    credit: Player.artist; trackPath: Player.path
                    entry: lcd.onAir
                    parentSource: lcd.parentSource
                    font.pointSize: Type.small
                    color: hovered ? Theme.color.textPrimary : Theme.color.textSecondary
                }

                Text {
                    id: separator
                    anchors.verticalCenter: parent.verticalCenter
                    visible: Player.artist !== "" && Player.album !== ""
                    text: "—"
                    font.pointSize: Type.small
                    color: Theme.color.textSecondary
                }

                Text {
                    id: album
                    anchors.verticalCenter: parent.verticalCenter
                    objectName: "playerAlbum"
                    visible: Player.album !== ""
                    width: Player.artist === "" ? Math.min(implicitWidth, context.textWidth) : Math.min(implicitWidth, (context.textWidth - separator.implicitWidth - Metrics.gap12) / 2) // derived: share the available context row
                    text: Player.album
                    elide: Text.ElideRight
                    font.pointSize: Type.small
                    color: albumHover.hovered && (lcd.parentSource !== "" || Player.albumId !== 0) ? Theme.color.textPrimary : Theme.color.textSecondary

                    HoverHandler {
                        id: albumHover
                        enabled: (lcd.parentSource !== "" || Player.albumId !== 0)
                        cursorShape: Qt.PointingHandCursor
                    }
                    TapHandler {
                        enabled: (lcd.parentSource !== "" || Player.albumId !== 0)
                        onTapped: {
                            const source = lcd.parentSource
                            const albumId = Player.albumId
                            const open = function() { PlayingRoutes.openAlbum(Sources, Navigation, source, albumId) }
                            const window = lcd.Window.window
                            if (source && typeof window?.deferNavigation === "function") window.deferNavigation(open)
                            else open()
                        }
                    }
                }
            }
        }
    }

    SeekBar {
        objectName: "playerSeek"
        visible: !Player.live && !lcd.tall
        anchors.bottom: parent.bottom
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: lcd.radius
        anchors.rightMargin: lcd.radius
        position: visible ? Player.position : 0
        duration: Player.duration
        bubbleText: Player.clock(hoverSeconds)
        loopStart: Controls.loopState > 0 ? Controls.loopStart : -1
        loopEnd: Controls.loopState > 1 ? Controls.loopEnd : -1
        onSeek: (seconds) => Player.seek(seconds)
    }
}
