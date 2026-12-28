import QtQuick
import app.chilpa.kit
import app.chilpa.mixtapes
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// A random mix of a collection's songs. They are counted as it opens, which
// asks the sources for what is not here, and it says how many could be mixed
// before anything plays. Closing it in any way ends the mix.
Modal {
    id: mixer
    objectName: "mixtapeMixer"
    preferredWidth: Metrics.playlistModalWidth
    property double mixtapeId: 0
    property string name
    // What `mixReady` said, or null while they are counted.
    property var counted: null
    property int size: 0
    readonly property var sizes: counted?.sizes || []
    readonly property string error: counted?.error || ""

    function show(id, named) {
        mixtapeId = id
        name = named
        counted = null
        size = 0
        open()
        pane.forceActiveFocus()
        Mixtapes.mix(id)
    }
    function play() {
        if (sizes.length === 0) return
        // Zero is a mix that ended meanwhile, and there is nothing to play of it.
        if (Mixtapes.playMix(counted.ticket, size) === 0) { counted = null; Mixtapes.mix(mixtapeId); return }
        close()
    }
    onClosed: Mixtapes.dropMix(counted?.ticket || 0)
    Component.onDestruction: if (opened) Mixtapes.dropMix(counted?.ticket || 0)
    Connections {
        target: Mixtapes
        enabled: mixer.opened
        function onMixReady(answer) {
            if (mixer.counted !== null) return
            mixer.counted = JSON.parse(answer)
            mixer.size = mixer.sizes[0] || 0
        }
        // It could not even begin; the window says why.
        function onRefused(reason) { if (mixer.counted === null) mixer.close() }
    }

    Column {
        id: pane
        width: parent.width
        spacing: Metrics.gap12
        Keys.onPressed: event => {
            if (event.key !== Qt.Key_Return && event.key !== Qt.Key_Enter) return
            event.accepted = true
            if (!event.isAutoRepeat) mixer.play()
        }
        Line { text: I18n.tr("DJ mix", I18n.rev); font.pointSize: Type.titleSmall; font.weight: Type.bold; color: Theme.color.textPrimary }
        Line { text: mixer.name; maximumLineCount: 2; elide: Text.ElideRight }
        Line { objectName: "mixtapeMixCounting"; visible: mixer.counted === null; text: I18n.tr("Counting its songs…", I18n.rev) }
        Line { objectName: "mixtapeMixCounted"; visible: mixer.sizes.length > 0; text: mixer.sizes.length > 0 ? I18n.trCount("{} song to choose from", "{} songs to choose from", mixer.counted.distinct, I18n.rev) : ""; color: Theme.color.textPrimary }
        Line { objectName: "mixtapeMixMissed"; visible: (mixer.counted?.missed || 0) > 0; text: I18n.trCount("{} item could not be read", "{} items could not be read", mixer.counted?.missed || 0, I18n.rev) }
        Line { objectName: "mixtapeMixError"; visible: mixer.error !== ""; text: mixer.error; color: Theme.color.statusNegative }
        Item {
            visible: mixer.sizes.length > 0
            width: parent.width
            height: choice.height
            Line { anchors.left: parent.left; anchors.right: choice.left; anchors.rightMargin: Metrics.gap12; anchors.verticalCenter: parent.verticalCenter; text: I18n.tr("Songs in the mix", I18n.rev) }
            SelectField {
                id: choice
                objectName: "mixtapeMixSize"
                anchors.right: parent.right
                // The last one is all there are.
                options: mixer.sizes.map((size, at) => at === mixer.sizes.length - 1 ? I18n.trArgs("All ({})", [size], I18n.rev) : String(size))
                values: mixer.sizes.map(String)
                value: String(mixer.size)
                onPicked: value => mixer.size = Number(value)
            }
        }
        Line { objectName: "mixtapeMixWarning"; visible: mixer.sizes.length > 0; text: I18n.tr("This replaces the queue.", I18n.rev) }
        Flow {
            width: parent.width
            topPadding: Metrics.gap8
            spacing: Metrics.gap8
            layoutDirection: Qt.RightToLeft
            PillButton { objectName: "mixtapeMixPlay"; kind: "primary"; glyph: Icons.playerPlayFilled; filled: true; enabled: mixer.sizes.length > 0; text: I18n.tr("Play mix", I18n.rev); onClicked: mixer.play() }
            PillButton { objectName: "mixtapeMixCancel"; text: mixer.error !== "" ? I18n.tr("Close", I18n.rev) : I18n.tr("Cancel", I18n.rev); onClicked: mixer.close() }
        }
    }
    component Line: Text {
        width: parent.width
        textFormat: Text.PlainText
        wrapMode: Text.Wrap
        font.pointSize: Type.body
        color: Theme.color.textSecondary
    }
}
