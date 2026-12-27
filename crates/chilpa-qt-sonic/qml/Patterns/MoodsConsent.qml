import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// The one question before anything is downloaded: what the plugin may do, all
// of it, and how much comes down.
Modal {
    id: consent
    objectName: "moodsConsent"
    property var asks: ({})
    signal accepted(int question)
    signal declined(int question)

    // Every way out that is not Turn on says no.
    property bool answered: false
    onOpened: { answered = false; notNow.forceActiveFocus() }
    onClosed: if (!answered) { answered = true; declined(asks.revision) }
    // The question went away by itself.
    function leave() { answered = true; close() }
    function accept() { answered = true; close(); accepted(asks.revision) }

    function permission(one) {
        if (one.kind === "network" && one.domains.length > 0) return I18n.trArgs("Download its models from {}", [one.domains.join(", ")], I18n.rev)
        if (one.kind === "storage") return I18n.tr("Keep its own files on this computer", I18n.rev)
        return one.says
    }
    readonly property var permissions: (asks.permissions || []).map(permission)
        .concat(asks.account ? [I18n.trArgs("Use your account at {}", [asks.account], I18n.rev)] : [])
    readonly property string download: asks.size ? (asks.models_bytes === null ? I18n.trArgs("One download of about {}, and its models after it.", [asks.size], I18n.rev)
            : I18n.trArgs("One download of about {}.", [asks.size], I18n.rev))
        : asks.models_bytes === null ? I18n.tr("It downloads its models. The plugin does not say how large they are.", I18n.rev) : ""

    Column {
        width: parent.width
        spacing: Metrics.gap12
        component Said: Text { width: parent.width; textFormat: Text.PlainText; wrapMode: Text.Wrap; visible: text !== ""; font.pointSize: Type.body; color: Theme.color.textSecondary }

        Said { text: I18n.tr("Turn on Moods?", I18n.rev); font.pointSize: Type.titleSmall; font.weight: Type.bold; color: Theme.color.textPrimary }
        Said { objectName: "consentChanged"; text: consent.asks.changed ? I18n.tr("The plugin asks for something different from what you accepted. Check it again.", I18n.rev) : ""; color: Theme.color.statusWarning }
        Said { text: I18n.tr("The Mood plugin will be able to:", I18n.rev); color: Theme.color.textPrimary }
        Repeater {
            model: consent.permissions
            Row {
                required property string modelData
                width: parent.width
                spacing: Metrics.gap8
                Icon { id: mark; glyph: Icons.check; size: Metrics.iconSm; color: Theme.color.textSecondary }
                Said { objectName: "consentPermission"; width: parent.width - mark.width - parent.spacing; text: parent.modelData }
            }
        }
        Said { objectName: "consentNotice"; text: consent.asks.notice || "" }
        Said { objectName: "consentDownload"; text: [consent.download, I18n.tr("Your music never leaves this computer.", I18n.rev)].join(" ").trim(); color: Theme.color.textPrimary }
        Said { objectName: "consentReplaces"; text: consent.asks.replaces ? I18n.trArgs("It takes the place of version {} of the plugin.", [consent.asks.replaces], I18n.rev) : "" }
        Said { objectName: "consentInfinite"; text: consent.asks.infinite ? I18n.tr("Infinite play turns on too. You can change it in Settings.", I18n.rev) : "" }
        Flow {
            id: actions
            width: parent.width
            layoutDirection: Qt.RightToLeft
            spacing: Metrics.gap8
            PillButton { objectName: "consentAccept"; maximumWidth: actions.width; kind: "primary"; text: I18n.tr("Turn on", I18n.rev); onClicked: consent.accept() }
            PillButton { id: notNow; objectName: "consentDecline"; maximumWidth: actions.width; text: I18n.tr("Not now", I18n.rev); onClicked: consent.close() }
        }
    }
}
