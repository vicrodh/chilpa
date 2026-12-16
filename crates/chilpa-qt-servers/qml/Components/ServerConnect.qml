import QtQuick
import app.chilpa.servers
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// How a server is reached, before it is tested: its address and, for the
// kinds that sign in, who signs in (with an API key, optional: it names the
// account when the server cannot). A media or Jellyfin server on this
// network is chosen from what a search found, or typed. Plex has nothing to
// type: its code comes next. Editing keeps the saved sign-in unless changed.
Column {
    id: form
    property string kind: ""
    property var setup: ({})
    property bool editing: false
    property bool preview: false
    readonly property alias address: addressField.text
    readonly property alias user: userField.text
    readonly property alias secret: secretField.text
    readonly property alias away: awayField.text
    readonly property alias headers: headerRows.rows
    // OpenSubsonic and Jellyfin keep an address away from home and a
    // proxy's headers; Plex finds its own addresses.
    readonly property bool twoAddresses: kind === "subsonic" || kind === "jellyfin"
    property bool useKey: false
    property bool quick: false
    property bool changeSignIn: false
    readonly property bool signsIn: kind === "subsonic" || kind === "jellyfin"
    readonly property bool asksSignIn: signsIn && (!editing || changeSignIn)
    readonly property bool ready: kind === "plex" && !editing ? true
        : address.trim() !== "" && (!asksSignIn || quick || (useKey ? secret !== "" : user.trim() !== ""))
    readonly property bool searches: kind === "dlna" || kind === "jellyfin"
    readonly property var found: searches && setup.step === "address" ? setup.choices || [] : []
    signal submitted()
    spacing: Metrics.gap8

    Component.onCompleted: {
        addressField.text = editing ? setup.address || "" : ""
        awayField.text = editing ? setup.away || "" : ""
        headerRows.rows = editing ? (setup.headers || []).map(header => ({name: header.name, value: header.value})) : []
    }

    Text {
        visible: form.kind === "plex" && !form.editing
        width: parent.width
        text: I18n.tr("Nothing to type here. You need a browser where you can sign in to your Plex account.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }

    // A server found on this network, chosen by a click.
    ServerFound {
        visible: form.searches
        width: parent.width
        kind: form.kind
        setup: form.setup
        editing: form.editing
        preview: form.preview
        found: form.found
        chosen: addressField.text
        onPicked: (address) => addressField.text = address
    }

    Text {
        visible: addressField.visible
        width: parent.width
        topPadding: form.searches ? Metrics.gap8 : 0
        text: form.kind === "dlna" ? I18n.tr("Address of the media server, or of its description", I18n.rev) : I18n.tr("Server address", I18n.rev)
        font.pointSize: Type.small
        color: Theme.color.textSecondary
    }
    TextField {
        id: addressField
        objectName: "serverAddress"
        visible: form.kind !== "plex" || form.editing
        width: parent.width
        placeholder: form.kind === "dlna" ? "192.168.0.20:8200" : form.kind === "jellyfin" ? "http://music.lan:8096" : "http://music.lan:4533"
        onAccepted: form.submitted()
    }
    Text {
        visible: form.twoAddresses
        width: parent.width
        topPadding: Metrics.gap4
        text: I18n.tr("Address away from home (optional)", I18n.rev)
        font.pointSize: Type.small
        color: Theme.color.textSecondary
    }
    TextField {
        id: awayField
        objectName: "serverAway"
        visible: form.twoAddresses
        width: parent.width
        placeholder: "https://music.example.org"
        onAccepted: form.submitted()
    }
    Text {
        visible: form.twoAddresses
        width: parent.width
        text: I18n.tr("Used when the server address stops answering, as away from home; the server address is used again as soon as it answers.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.small
        color: Theme.color.textTertiary
    }
    ServerHeaders {
        id: headerRows
        objectName: "serverHeaders"
        visible: form.twoAddresses
        width: parent.width
    }
    CircleCheck {
        objectName: "serverChangeSignIn"
        visible: form.editing && form.kind !== "dlna"
        width: parent.width
        checkable: false
        checked: form.changeSignIn
        text: form.kind === "plex" ? I18n.tr("Sign in to Plex again", I18n.rev) : I18n.tr("Change the sign-in", I18n.rev)
        onClicked: form.changeSignIn = !form.changeSignIn
    }
    Text {
        objectName: "serverSignInMoved"
        visible: form.editing && form.setup.signInMoved === true
        width: parent.width
        text: I18n.tr("The address changed, so sign in again.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.small
        color: Theme.color.statusWarning
    }
    CircleCheck {
        objectName: "serverUseKey"
        visible: form.asksSignIn && form.kind === "subsonic"
        width: parent.width
        checkable: false
        checked: form.useKey
        text: I18n.tr("Sign in with an API key instead (OpenSubsonic servers that offer one)", I18n.rev)
        onClicked: { form.useKey = !form.useKey; secretField.text = "" } // a secret never goes out as the other kind
    }
    CircleCheck {
        objectName: "serverQuick"
        visible: form.asksSignIn && form.kind === "jellyfin"
        width: parent.width
        checkable: false
        checked: form.quick
        text: I18n.tr("Sign in with Quick Connect: approve a code in a Jellyfin app where you are signed in", I18n.rev)
        onClicked: form.quick = !form.quick
    }
    TextField {
        id: userField
        objectName: "serverUser"
        visible: form.asksSignIn && !form.quick
        width: parent.width
        placeholder: form.useKey ? I18n.tr("User (optional)", I18n.rev) : I18n.tr("User", I18n.rev)
        onAccepted: form.submitted()
    }
    Text {
        objectName: "serverUserHelp"
        visible: userField.visible && form.kind === "subsonic" && form.useKey
        width: parent.width
        text: I18n.tr("The name or email the server knows your account by.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.small
        color: Theme.color.textTertiary
    }
    TextField {
        id: secretField
        objectName: "serverSecret"
        visible: form.asksSignIn && !form.quick
        width: parent.width
        secret: true
        placeholder: form.useKey ? I18n.tr("API key", I18n.rev) : I18n.tr("Password", I18n.rev)
        onAccepted: form.submitted()
    }
    // Some Subsonic servers check the token against a secret of their own,
    // not the account's password, and find the account by its email.
    Text {
        objectName: "serverSecretHelp"
        visible: secretField.visible && form.kind === "subsonic" && !form.useKey
        width: parent.width
        text: I18n.tr("Some servers want an app password or API key here instead of your account password, and your email as the user.", I18n.rev)
        wrapMode: Text.WordWrap
        font.pointSize: Type.small
        color: Theme.color.textTertiary
    }
}
