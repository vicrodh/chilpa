import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// A server that reads only the password itself, before it is sent: where
// it goes, how, and on which networks. Only the token went so far; nothing
// more goes until the user says so (`Servers.sendPassword`).
Column {
    id: asked
    property var setup: ({})
    readonly property string address: setup.address || ""
    readonly property bool plain: address.indexOf("http://") === 0
    // "Send the password only on this network", as the server had it, until
    // it is switched here.
    property bool onlyHere: setup.passwordThisNetwork !== false
    readonly property string unknown: setup.networkUnknown || ""
    // Where this computer cannot tell its network, as on macOS and Windows,
    // there is no switch: it goes over https, or inside the LAN.
    readonly property bool readable: setup.networkReadable !== false
    // Kept with a token, it refuses the token now: from a network it was
    // never signed in from, the password itself does not go to it. Where
    // no network is read, the warning above is all.
    readonly property bool impostor: setup.tokenKept === true && plain && readable && setup.networkKnown !== true
    // Over https, with the switch off, or on a network that can be told.
    readonly property bool ready: !impostor && (!plain || !onlyHere || !readable || unknown === "")
    spacing: Metrics.gap8

    Text {
        objectName: "serverPasswordAsked"
        width: parent.width
        text: asked.setup.tokenKept === true ? I18n.tr("This server no longer accepts the token sign-in.", I18n.rev)
            : I18n.tr("This server reads only the password itself.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.bodyLarge
        font.weight: Type.semibold
        color: Theme.color.textPrimary
    }
    Text {
        objectName: "serverPasswordTokenBefore"
        visible: asked.setup.tokenKept === true
        width: parent.width
        text: I18n.tr("It took the token before. A server that refuses it now can be another machine posing as yours, above all on a network you do not know.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.body
        color: Theme.color.statusWarning
    }
    Text {
        objectName: "serverPasswordWhere"
        width: parent.width
        text: asked.impostor ? I18n.tr("Chilpa does not send your password itself to it from this network, which you never signed in from. If you trust this server, remove it and add it again.", I18n.rev)
            : asked.plain ? I18n.trArgs("To sign in, Chilpa would send your password as it is, over plain http, to {}. Anyone on the network can read it on the way. Send it only if this is your own network.", [asked.address], I18n.rev)
            : I18n.trArgs("To sign in, Chilpa would send your password as it is, over https, to {}.", [asked.address], I18n.rev)
        textFormat: Text.PlainText
        wrapMode: Text.WrapAtWordBoundaryOrAnywhere
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
    Row {
        visible: asked.plain && !asked.impostor && asked.readable
        width: parent.width
        spacing: Metrics.gap12
        Toggle {
            id: onlyHereSwitch
            objectName: "serverPasswordOnlyHere"
            checked: asked.onlyHere
            Accessible.name: onlyHereTitle.text
            onToggled: on => asked.onlyHere = on
        }
        Column {
            width: parent.width - onlyHereSwitch.width - parent.spacing
            spacing: Metrics.gap4
            Text {
                id: onlyHereTitle
                width: parent.width
                text: I18n.tr("Send the password only on this network", I18n.rev)
                wrapMode: Text.WordWrap
                font.pointSize: Type.body
                color: Theme.color.textPrimary
            }
            Text {
                objectName: "serverPasswordNetworkSaid"
                width: parent.width
                text: !asked.onlyHere ? I18n.tr("With this off, Chilpa sends it on every network where this address is a local one, a café's included.", I18n.rev)
                    : asked.unknown !== "" ? asked.unknown.charAt(0).toUpperCase() + asked.unknown.slice(1)
                    : asked.setup.networkKnown === true ? I18n.tr("This network is one you signed in from before.", I18n.rev)
                    : I18n.tr("Chilpa adds this network and sends the password only on it and on the others you signed in from. A café or hotel network can use the same addresses as your home: add it only if this network is yours.", I18n.rev)
                wrapMode: Text.WordWrap
                font.pointSize: Type.small
                color: asked.onlyHere && asked.unknown !== "" ? Theme.color.statusWarning : Theme.color.textSecondary
            }
        }
    }
}
