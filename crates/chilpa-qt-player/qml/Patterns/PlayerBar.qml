import "qrc:/qt/qml/app/chilpa/sources/qml/Components" as Presentation
import QtQuick
import app.chilpa
import app.chilpa.sources
import "qrc:/qt/qml/app/chilpa/dsp/qml/Components" as DspUi
import app.chilpa.kit
import app.chilpa.ambient
import app.chilpa.controls
import app.chilpa.details
import app.chilpa.mini
import app.chilpa.immersive
import app.chilpa.waveform
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/qml/Components"
import "../Components"
import "qrc:/qt/qml/app/chilpa/controls/qml/Components" as Parts
import "qrc:/qt/qml/app/chilpa/waveform/qml/Components" as Wave

// The player (design/02 7): transport, the "LCD" with what plays, and the
// actions for the active output. It floats over the content or spans the
// window at its bottom or top (`PlayerLayout`); at the top it grows, and
// opens what it opens, downward.
Item {
    id: bar

    // The panels on the right are set aside by the screen (the metadata
    // editor). Their buttons then bring the panel back as it was, rather than
    // closing what is not showing.
    property bool panelAside: false
    readonly property bool displayView: Presentation.DisplayMode.active
    signal showPanel()
    // A volume key was pressed: the level shows for a moment.
    function peekVolume() { volumeControl.peek() }

    // Brings the set-aside panel back with `which` open.
    function reveal(which) {
        if (which === "queue")
            SettingsModel.queueOpen = true
        else if (which === "details")
            Details.open = true
        else
            SettingsModel.lyricsOpen = true
        showPanel()
    }

    CastPicker { id: castPicker }
    Timer { interval: Motion.refresh; repeat: true; running: Cast.active; triggeredOnStart: true; onTriggered: Cast.refresh() }
    // Standing tall with the waveform seek in a band above everything else,
    // which stays where it was (the owner, 2026-10-09).
    readonly property bool tall: Waveform.open
    readonly property bool onTop: !displayView && PlayerLayout.mode === "top"
    readonly property bool docked: displayView || PlayerLayout.mode !== "floating"
    implicitHeight: tall ? Metrics.playerHeightTall : Metrics.playerHeight
    // Only a floating bar covers the content's end.
    Binding { target: Metrics; property: "playerSpace"; value: !displayView && PlayerLayout.mode === "floating" ? bar.implicitHeight : 0 }

    // The pointer is over the bar: it does not step away from under it.
    readonly property bool pointed: area.containsMouse

    // The bar floats over the content: the pointer, a click in its empty
    // space and the wheel stay here instead of reaching the list beneath.
    // no cursor: keeps the pointer and the wheel off the list beneath
    MouseArea {
        id: area
        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        onWheel: (wheel) => wheel.accepted = true
    }


    ElevatedShadow { target: panel; radius: panel.radius; subtle: bar.docked }

    Rectangle {
        id: panel
        anchors.fill: parent
        radius: Metrics.radiusPlayer
        // Half alpha over the dynamic background, so the field shows through.
        color: bar.docked
            ? (Theme.ambient ? Theme.color.ambientSidebar : Theme.color.surfaceSidebar)
            : (Theme.ambient ? Theme.color.ambientPlayer : Theme.color.surfacePlayer)

        Edge {}
    }

    // The bar as it always was: the band does not move it. At the top the
    // band opens under it instead of over it.
    Item {
        id: body
        anchors.left: parent.left
        anchors.right: parent.right
        y: bar.onTop ? 0 : parent.height - height
        height: Metrics.playerHeight
    }
    // Only while the bar stands tall: hidden, it still followed the bar's
    // width, and the bar follows every pixel a panel moves.
    Loader {
        objectName: "playerBand"
        active: bar.tall && bar.visible
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: Metrics.playerPadLeft
        anchors.rightMargin: Metrics.playerPadRight
        y: Math.round(bar.onTop ? (body.height + parent.height - height) / 2 : (lcd.y - height) / 2) // derived: centered between the song card's row and the bar's far edge
        height: Metrics.waveformBand
        sourceComponent: Wave.WaveformBand {}
    }

    Row {
        id: transport
        anchors.left: parent.left
        anchors.leftMargin: Metrics.playerPadLeft
        anchors.verticalCenter: body.verticalCenter
        spacing: Metrics.gap4

        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            tip: I18n.tr("Shuffle", I18n.rev)
            glyph: Icons.arrowsShuffle
            size: Metrics.button26
            tone: Player.shuffle ? "accent" : "secondary"
            onClicked: Player.toggleShuffle()
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            visible: SettingsModel.extraControls
            tip: I18n.tr("Back 10 seconds", I18n.rev)
            glyph: SourceGlyphs.backTen
            iconFamily: SourceGlyphs.font
            size: Metrics.button26
            // The ring and its "10" fill their glyph edge to edge; at the
            // small size of the buttons around them the digits get lost.
            iconSize: Metrics.iconNav
            onClicked: Player.nudge(-10)
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            tip: I18n.tr("Previous", I18n.rev)
            glyph: Icons.playerSkipBackFilled
            filled: true
            iconSize: Metrics.iconSkip
            tone: "primary"
            onClicked: Player.previous()
        }
        Parts.PlayButton { anchors.verticalCenter: parent.verticalCenter }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            tip: I18n.tr("Next", I18n.rev)
            glyph: Icons.playerSkipForwardFilled
            filled: true
            iconSize: Metrics.iconSkip
            tone: "primary"
            onClicked: Player.next()
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            visible: SettingsModel.extraControls
            tip: I18n.tr("Forward 10 seconds", I18n.rev)
            glyph: SourceGlyphs.forwardTen
            iconFamily: SourceGlyphs.font
            size: Metrics.button26
            iconSize: Metrics.iconNav
            onClicked: Player.nudge(10)
        }
        // The A-B loop beside the transport, with the extra controls.
        LoopButton {
            anchors.verticalCenter: parent.verticalCenter
            visible: SettingsModel.extraControls && !Cast.active
        }
        IconButton {
            anchors.verticalCenter: parent.verticalCenter
            objectName: "playerRepeat"
            tip: I18n.tr("Repeat", I18n.rev)
            glyph: Player.repeat === 2 ? Icons.repeatOnce : Icons.repeat
            size: Metrics.button26
            tone: Player.repeat > 0 ? "accent" : "secondary"
            onClicked: Player.cycleRepeat()
        }
        PlayingHeart { anchors.verticalCenter: parent.verticalCenter; size: Metrics.button26 }
    }

    Row {
        id: actions
        anchors.right: parent.right
        anchors.rightMargin: Metrics.playerPadRight
        anchors.verticalCenter: body.verticalCenter
        spacing: Metrics.gap4

        // How the window looks: today the background behind it; the other
        // views of the player join this menu as they come.
        IconButton {
            id: viewButton
            objectName:"playerViewMode"
            anchors.verticalCenter: parent.verticalCenter
            tip: I18n.tr("View", I18n.rev)
            glyph: Lucide.proportions
            iconFamily: Lucide.font
            // It opens a menu of several choices: lit only while that menu
            // is open, never for the choice in force.
            checked: viewMenu.opened
            onClicked: viewMenu.opened ? viewMenu.close() : viewMenu.show()

            Presentation.PlayerViewMenu { id:viewMenu; objectName:"playerViewMenu"; onTop:bar.onTop; triggerWidth:viewButton.width; triggerHeight:viewButton.height }
        }
        Parts.VolumeControl {
            id: volumeControl
            opensDown: bar.onTop
            anchors.verticalCenter: parent.verticalCenter
            visible: bar.width >= Metrics.playerNoVolume
        }
        Presentation.DisplayPlayerIntegration { bar:bar }

        IconButton {
            id: optionsButton
            tip: I18n.tr("Playback options", I18n.rev)
            glyph: Lucide.settings2
            iconFamily: Lucide.font
            // Lit when something differs from how it came.
            checked: options.opened || !Player.gapless || (Player.normalize && Player.normalizeApplies)
            onClicked: options.opened ? options.close() : options.open()

            PlaybackOptions {
                id: options
                x: optionsButton.width - width
                y: bar.onTop ? parent.height + Metrics.gap10 : -height - Metrics.gap10
            }
        }
        IconButton {
            tip: Cast.active ? Cast.destination : I18n.tr("Play on", I18n.rev)
            glyph: Cast.active && lcd.castState.icon === "dlna" ? SourceGlyphs.dlna : SourceGlyphs.castAudio
            iconFamily: SourceGlyphs.font
            tone: Cast.active ? "accent" : "secondary"
            checked: Cast.active || castPicker.opened
            onClicked: castPicker.show(this)
        }
        DspUi.DspControl {}
        IconButton {
            id: detailsButton
            objectName: "playerDetails"
            // By the other controls, not by the card as it is: the card gives
            // this button its room, so asking it would turn it off and on.
            readonly property real others: actions.children.reduce((sum, item) => sum + (item !== detailsButton && item.visible ? item.width + actions.spacing : 0), 0)
            visible: bar.width - transport.x - transport.width - lcd.beside * 2 - others - width - actions.anchors.rightMargin >= Metrics.playerCardMin // derived: a gap on each side of the card
            tip: I18n.tr("Details", I18n.rev)
            glyph: Icons.user
            checked: Details.open && !bar.panelAside
            onClicked: bar.panelAside ? bar.reveal("details") : Details.open = !Details.open
        }
        IconButton {
            tip: I18n.tr("Lyrics", I18n.rev)
            glyph: Icons.quote
            checked: SettingsModel.lyricsOpen && !bar.panelAside
            onClicked: bar.panelAside ? bar.reveal("lyrics") : SettingsModel.lyricsOpen = !SettingsModel.lyricsOpen
        }
        IconButton {
            tip: I18n.tr("Queue", I18n.rev)
            glyph: Icons.listDetails
            checked: SettingsModel.queueOpen && !bar.panelAside
            onClicked: bar.panelAside ? bar.reveal("queue") : SettingsModel.queueOpen = !SettingsModel.queueOpen
        }
        // The caret: up, the bar stands tall with the waveform seek.
        IconButton {
            objectName: "playerUnfold"
            tip: Waveform.open ? I18n.tr("Plain seek bar", I18n.rev) : I18n.tr("Waveform", I18n.rev)
            // At the top the band opens downward, and the caret says so.
            glyph: Waveform.open !== bar.onTop ? Icons.chevronDown : Icons.chevronUp
            onClicked: Waveform.open = !Waveform.open
        }
    }

    PlayerLcd {
        id: lcd
        tall: bar.tall
        readonly property int beside: bar.docked ? Metrics.modalInset : Metrics.gap10
        anchors.left: transport.right
        anchors.leftMargin: beside
        anchors.right: actions.left
        anchors.rightMargin: beside
        anchors.verticalCenter: body.verticalCenter
        showTimes: bar.width >= Metrics.playerNoTimes
    }

    QualityTooltip {
        anchors.horizontalCenter: parent.horizontalCenter
        y: bar.onTop ? parent.height + Metrics.gap10 : -height - Metrics.gap10
        visible: lcd.qualityHovered && (Player.playing || Cast.active)
        z: Metrics.tooltipLayer
    }
}
