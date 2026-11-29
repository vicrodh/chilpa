import QtQuick
import app.chilpa.kit
import app.chilpa
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A request that made no list: one the model turned down as not a list,
// with what it suggests instead, or one that failed, with why and the way
// on. AI Lists never asks again on its own.
Rectangle {
    id: card
    // {refusal: {suggestion}} or {error: {kind, retry_after_s, status}}, and the run.
    property var job: ({})
    property string provider: ""
    signal suggest(string text)
    signal retry()
    signal back()

    readonly property var refusal: job.refusal || null
    readonly property var failure: job.error || ({})
    readonly property string kind: refusal ? "refusal" : (failure.kind || "provider")
    readonly property string title: kind === "refusal" ? I18n.tr("AI Lists only makes playlists and recommends songs or albums.", I18n.rev)
        : kind === "key" ? I18n.trArgs("{} did not accept the key.", [provider], I18n.rev)
        : kind === "limit" ? (failure.retry_after_s > 0 ? I18n.trCount("The provider asked to wait {} second.", "The provider asked to wait {} seconds.", failure.retry_after_s, I18n.rev) : I18n.tr("The provider asked to wait.", I18n.rev))
        : kind === "credit" ? I18n.tr("Your account with the provider has no credit left.", I18n.rev)
        : kind === "offline" ? I18n.tr("Chilpa is in offline mode.", I18n.rev)
        : kind === "network" ? I18n.tr("The provider could not be reached.", I18n.rev)
        : kind === "local_unreachable" ? I18n.tr("Nothing answers at the local model's address.", I18n.rev)
        : kind === "answer" ? I18n.tr("The model's answer was not a list AI Lists can read.", I18n.rev)
        : kind === "library" ? I18n.tr("Chilpa could not read the library.", I18n.rev)
        : I18n.trArgs("The provider answered with an error ({}).", [failure.status || ""], I18n.rev)
    readonly property string detail: kind === "refusal" ? ""
        : kind === "key" ? I18n.tr("It may have been revoked or mistyped. Nothing was sent besides the check.", I18n.rev)
        : kind === "limit" || kind === "credit" ? I18n.tr("Your account hit its rate limit or its credit. AI Lists does not retry on its own.", I18n.rev)
        : kind === "offline" ? I18n.tr("Your recent lists still open. A new one needs the network, a local model too: offline mode starts the plugin without any.", I18n.rev)
        : kind === "local_unreachable" ? I18n.tr("Start Ollama or LM Studio, or check the address in the plugin's settings.", I18n.rev)
        : kind === "answer" ? I18n.tr("Nothing was created. Trying again asks the model once more.", I18n.rev)
        : I18n.tr("Nothing was created.", I18n.rev)

    implicitHeight: body.implicitHeight + Metrics.gap16 * 2 // derived: padding above and below
    radius: Metrics.radiusPanel
    color: Theme.color.surfacePanel
    border.color: kind === "refusal" ? Theme.color.strokeHairline : Theme.color.statusNegative

    Column {
        id: body
        anchors { left: parent.left; right: parent.right; top: parent.top; margins: Metrics.gap16 }
        spacing: Metrics.gap8
        Text {
            visible: card.kind === "refusal"
            text: I18n.tr("Not a list", I18n.rev)
            color: Theme.color.textTertiary
            font.pixelSize: Type.small
            font.weight: Type.semibold
        }
        Text {
            visible: card.kind === "refusal"
            width: body.width
            elide: Text.ElideRight
            text: I18n.trArgs("“{}”", [(card.job.run || {}).prompt || ""], I18n.rev)
            color: Theme.color.textSecondary
            font.pixelSize: Type.row
        }
        Text { objectName: "slopStateTitle"; width: body.width; wrapMode: Text.WordWrap; text: card.title; color: Theme.color.textPrimary; font.pixelSize: Type.body; font.weight: Type.semibold }
        Text { width: body.width; wrapMode: Text.WordWrap; visible: text !== ""; text: card.detail; color: Theme.color.textSecondary; font.pixelSize: Type.row }
        Row {
            visible: card.kind === "refusal" && !!card.refusal && card.refusal.suggestion !== ""
            spacing: Metrics.gap8
            Text { text: I18n.tr("Maybe", I18n.rev); color: Theme.color.textTertiary; font.pixelSize: Type.row; anchors.verticalCenter: parent.verticalCenter }
            Chip { objectName: "slopSuggestion"; text: card.refusal ? card.refusal.suggestion : ""; onClicked: card.suggest(text) }
        }
        Row {
            spacing: Metrics.gap8
            PillButton {
                objectName: "slopConnect"
                visible: card.kind === "key" || card.kind === "local_unreachable"
                kind: "primary"
                text: I18n.tr("Connect a model", I18n.rev)
                onClicked: Navigation.goKey("settings", "plugins")
            }
            PillButton {
                objectName: "slopRetry"
                visible: ["limit", "network", "answer", "provider", "local_unreachable"].indexOf(card.kind) >= 0
                text: I18n.tr("Try again", I18n.rev)
                onClicked: card.retry()
            }
            PillButton { objectName: "slopBack"; kind: "ghost"; text: I18n.tr("Back", I18n.rev); onClicked: card.back() }
        }
    }
}
