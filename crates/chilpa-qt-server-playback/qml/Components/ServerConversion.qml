import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// Whether a server's lossless tracks are converted to Opus before they play,
// and at what bitrate. Away from home is offered only to a server that has
// an address away from home; until then it says where that is set.
Column {
    id: conversion
    // `ServerPlayback.settings`: converts, convert, bitrate, bitrates, away.
    property var state: ({})
    readonly property var moments: ["never", "away", "always"]
    signal keep(string name, string value)

    visible: state.converts === true
    spacing: Metrics.gap8

    SettingText {
        width: parent.width
        title: I18n.tr("Lossless files", I18n.rev)
        description: I18n.tr("The server can convert them to Opus before they play, for a network that does not carry them well. A converted track is fetched whole first, and is never bit-perfect.", I18n.rev)
    }
    SegmentedControl {
        objectName: "serverConvert"
        options: [
            {text: I18n.tr("As they are", I18n.rev)},
            {text: I18n.tr("Away from home", I18n.rev), disabled: conversion.state.away !== true,
             tip: I18n.tr("Give the server an address away from home first.", I18n.rev)},
            {text: I18n.tr("Always converted", I18n.rev)}
        ]
        current: Math.max(0, conversion.moments.indexOf(conversion.state.convert || "never"))
        onActivated: (index) => conversion.keep("convert", conversion.moments[index])
    }
    Text {
        objectName: "serverConvertAway"
        visible: conversion.state.away !== true
        width: parent.width
        text: I18n.tr("Away from home is offered once the server has an address away from home, in Edit.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.small
        color: Theme.color.textSecondary
    }
    Item {
        visible: (conversion.state.convert || "never") !== "never"
        width: parent.width
        height: visible ? bitrates.height : 0
        Text {
            anchors.left: parent.left
            anchors.verticalCenter: bitrates.verticalCenter
            text: I18n.tr("Bitrate", I18n.rev)
            font.pointSize: Type.body
            color: Theme.color.textPrimary
        }
        SegmentedControl {
            id: bitrates
            objectName: "serverBitrate"
            anchors.right: parent.right
            readonly property var rates: conversion.state.bitrates || []
            options: rates.map(kbps => ({text: I18n.trArgs("{} kbps", [String(kbps)], I18n.rev)}))
            current: rates.indexOf(conversion.state.bitrate)
            onActivated: (index) => conversion.keep("bitrate", String(rates[index]))
        }
    }
}
