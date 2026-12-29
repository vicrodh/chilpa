import QtQuick
import QtQuick.Controls.Basic
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"

// What a list of compositions is narrowed by: the sources it reads, and its
// works' periods and forms, each with how many works it would show.
IconButton {
    id: picker
    // {sources, periods, forms}, as the last answer offers them. An answer on
    // its way offers nothing: the choices stay until it is in.
    property var offered: ({})
    property var held: ({})
    onOfferedChanged: if (offered && offered.sources) held = offered
    property var excluded: []
    property var periods: []
    property var forms: []
    signal sourcesChosen(var excluded)
    signal chosen(var periods, var forms)
    readonly property bool narrowed: excluded.length + periods.length + forms.length > 0
    readonly property var sections: [
        {kind: "sources", title: I18n.tr("Sources", I18n.rev), choices: (held.sources || []).map(source => ({value: source.key, text: source.key === "local:default" ? I18n.tr("Local", I18n.rev) : source.label, on: !excluded.includes(source.key)}))},
        {kind: "periods", title: I18n.tr("Period", I18n.rev), choices: (held.periods || []).map(choice => ({value: choice.value, text: choice.label + " · " + choice.count, on: periods.includes(choice.value)}))},
        {kind: "forms", title: I18n.tr("Form", I18n.rev), choices: (held.forms || []).map(choice => ({value: choice.value, text: choice.label + " · " + choice.count, on: forms.includes(choice.value)}))}
    ].filter(section => section.choices.length > 1 || section.choices.some(choice => section.kind !== "sources" && choice.on))
    function turned(list, value) { return list.includes(value) ? list.filter(held => held !== value) : list.concat([value]) }
    function toggle(kind, value) {
        if (kind === "sources") sourcesChosen(turned(excluded, value))
        else if (kind === "periods") chosen(turned(periods, value), forms)
        else chosen(periods, turned(forms, value))
    }
    glyph: Icons.filter
    round: true
    checked: narrowed || panel.opened
    tip: I18n.tr("Filter", I18n.rev)
    onClicked: panel.opened ? panel.close() : panel.open()
    onVisibleChanged: if (!visible) panel.close()

    Popup {
        id: panel
        objectName: "workFiltersPanel"
        PopupInput { surface: panel }
        x: picker.width - width; y: picker.height + Metrics.gap6
        width: Metrics.sourcesPopoverWidth / 2 // derived: one column of the Library's own filters
        padding: Metrics.gap12
        margins: Metrics.gap10
        // A click outside closes it and is nothing else.
        modal: true
        dim: false
        closePolicy: Popup.CloseOnEscape | Popup.CloseOnReleaseOutside
        background: Item {
            Hold {}
            ElevatedShadow { target: surface; radius: surface.radius }
            Rectangle { id: surface; anchors.fill: parent; radius: Metrics.radiusMenu; color: Theme.color.surfaceRaised; Edge {} }
        }
        contentItem: Column {
            spacing: Metrics.gap12
            Flickable {
                objectName: "workFiltersScroll"
                width: parent.width
                height: Math.min(choices.height, panel.Overlay.overlay ? panel.Overlay.overlay.height / 2 : choices.height) // derived: at most half the window
                contentHeight: choices.height
                clip: true
                boundsBehavior: Flickable.StopAtBounds
                ScrollBar.vertical: ScrollBar {}
                Column {
                    id: choices
                    width: parent.width - Metrics.gap8
                    spacing: Metrics.gap12
                    Repeater {
                        model: picker.sections
                        Column {
                            id: section
                            required property var modelData
                            width: choices.width
                            spacing: Metrics.gap8
                            Text { text: section.modelData.title; font.pointSize: Type.small; font.weight: Type.semibold; color: Theme.color.textTertiary }
                            Flow {
                                width: parent.width
                                spacing: Metrics.gap6
                                Repeater {
                                    model: section.modelData.choices
                                    Chip {
                                        required property var modelData
                                        objectName: "workFilter:" + modelData.value
                                        text: modelData.text
                                        active: modelData.on
                                        onClicked: picker.toggle(section.modelData.kind, modelData.value)
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Row {
                anchors.right: parent.right
                spacing: Metrics.gap8
                PillButton {
                    objectName: "workFiltersReset"
                    enabled: picker.narrowed
                    text: I18n.tr("Reset", I18n.rev)
                    onClicked: {
                        if (picker.excluded.length > 0) picker.sourcesChosen([])
                        if (picker.periods.length + picker.forms.length > 0) picker.chosen([], [])
                    }
                }
                PillButton { kind: "primary"; text: I18n.tr("Done", I18n.rev); onClicked: panel.close() }
            }
        }
    }
}
