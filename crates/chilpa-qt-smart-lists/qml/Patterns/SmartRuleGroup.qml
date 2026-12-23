import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Components"
import "../Theme"

// Rules that go together: all of them, any, or none. A group holds one more
// level of groups; what is nested deeper (a Refine query can be) is kept as
// it is and said so. `edited` says the whole group.
Rectangle {
    id: box
    property var group: ({ match_mode: "all", rules: [] })
    property var fields: []
    property int depth: 1
    property int deepest: 2
    signal edited(var group)
    signal removed()

    readonly property var modes: ["all", "any", "none"]
    readonly property bool nested: depth > 1
    function put(rules) { edited(Object.assign({}, group, { rules: rules })) }
    function replace(at, rule) { const next = group.rules.slice(); next[at] = rule; put(next) }
    function take(at) { put(group.rules.filter((rule, i) => i !== at)) }
    function fresh() { return { kind: "condition", field: "genre", op: "is", value: { type: "text", value: "" } } }
    function counted(rule) { return rule.kind === "group" ? rule.rules.reduce((sum, inner) => sum + counted(inner), 0) : 1 }

    implicitHeight: content.implicitHeight + Metrics.gap12 * 2 // derived: padding above and below
    radius: Metrics.radiusCard
    color: nested ? Theme.color.fillField : Theme.color.surfaceWindow
    border.width: Metrics.hairline
    border.color: Theme.color.strokeHairline

    Column {
        id: content
        x: Metrics.gap12
        y: Metrics.gap12
        width: parent.width - Metrics.gap12 * 2 // derived: padding on both sides
        spacing: Metrics.gap10

        Item {
            width: parent.width
            height: Math.max(mode.height, away.height)
            SegmentedControl {
                id: mode
                objectName: "smartMode"
                options: [{ text: I18n.tr("All of these", I18n.rev) }, { text: I18n.tr("Any of these", I18n.rev) }, { text: I18n.tr("None of these", I18n.rev) }]
                current: Math.max(0, box.modes.indexOf(box.group.match_mode))
                onActivated: index => box.edited(Object.assign({}, box.group, { match_mode: box.modes[index] }))
            }
            IconButton {
                id: away
                objectName: "smartRemoveGroup"
                visible: box.nested
                anchors.right: parent.right
                anchors.verticalCenter: parent.verticalCenter
                size: Metrics.button24
                glyph: Icons.x
                tip: I18n.tr("Remove group", I18n.rev)
                onClicked: box.removed()
            }
        }
        // By count, so a rule being typed in keeps its field and its caret.
        Repeater {
            model: box.group.rules.length
            Item {
                id: slot
                required property int index
                readonly property var rule: box.group.rules[index] || ({ kind: "none" })
                readonly property string kind: rule.kind !== "group" ? rule.kind : box.depth < box.deepest ? "group" : "deep"
                // What cannot be asked now, as stars turned off, is kept unseen.
                visible: kind !== "condition" || box.fields.some(one => one.key === rule.field)
                width: content.width
                implicitHeight: kind === "group" ? inner.height : plain.height
                Loader { id: plain; width: slot.width; sourceComponent: slot.kind === "condition" ? one : slot.kind === "deep" ? deep : null }
                // A component cannot hold itself: the inner group comes by its file.
                Loader {
                    id: inner
                    width: slot.width
                    source: slot.kind === "group" ? "SmartRuleGroup.qml" : ""
                    onLoaded: {
                        item.depth = box.depth + 1
                        item.deepest = box.deepest
                        item.fields = Qt.binding(() => box.fields)
                        item.group = Qt.binding(() => slot.kind === "group" ? slot.rule : { match_mode: "all", rules: [] })
                    }
                }
                Connections {
                    target: inner.item
                    function onEdited(next) { box.replace(slot.index, next) }
                    function onRemoved() { box.take(slot.index) }
                }
                Component {
                    id: one
                    SmartRuleRow {
                        objectName: "smartRule"
                        width: slot.width
                        rule: slot.rule
                        fields: box.fields
                        onEdited: next => box.replace(slot.index, next)
                        onRemoved: box.take(slot.index)
                    }
                }
                Component {
                    id: deep
                    Item {
                        width: slot.width
                        height: Math.max(said.implicitHeight, drop.height)
                        Text {
                            id: said
                            objectName: "smartDeep"
                            anchors.left: parent.left
                            anchors.right: drop.left
                            anchors.rightMargin: Metrics.gap8
                            anchors.verticalCenter: parent.verticalCenter
                            text: I18n.trCount("{} rule in a deeper group, kept as it is", "{} rules in a deeper group, kept as they are", box.counted(slot.rule), I18n.rev)
                            wrapMode: Text.WordWrap
                            font.pointSize: Type.meta
                            color: Theme.color.textSecondary
                        }
                        IconButton {
                            id: drop
                            anchors.right: parent.right
                            anchors.verticalCenter: parent.verticalCenter
                            size: Metrics.button24
                            glyph: Icons.x
                            tip: I18n.tr("Remove group", I18n.rev)
                            onClicked: box.take(slot.index)
                        }
                    }
                }
            }
        }
        Text {
            objectName: "smartNoRules"
            visible: box.group.rules.length === 0
            width: parent.width
            text: box.nested ? I18n.tr("A group without rules changes nothing.", I18n.rev) : I18n.tr("Without rules the whole library is in; the order and the limit still apply.", I18n.rev)
            wrapMode: Text.WordWrap
            font.pointSize: Type.meta
            color: Theme.color.textSecondary
        }
        Row {
            spacing: Metrics.gap8
            PillButton { objectName: "smartAddRule"; glyph: Icons.plus; text: I18n.tr("Add rule", I18n.rev); onClicked: box.put(box.group.rules.concat([box.fresh()])) }
            PillButton {
                objectName: "smartAddGroup"
                visible: box.depth < box.deepest
                kind: "ghost"
                glyph: Icons.brackets
                text: I18n.tr("Add group", I18n.rev)
                onClicked: box.put(box.group.rules.concat([{ kind: "group", match_mode: "any", rules: [box.fresh()] }]))
            }
        }
    }
}
