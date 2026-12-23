import QtQuick
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "../Theme"

// How the tracks are ordered and where the list stops. `edited` says both,
// the limit as null when there is none.
Column {
    id: bar
    property var sort: ({ field: "artist", direction: "asc" })
    property var limit: null
    property var sorts: []
    // The most each number takes: tracks, minutes and per_artist.
    property var most: ({ tracks: 5000, minutes: 10080, per_artist: 100 })
    signal edited(var sort, var limit)

    readonly property var chosen: sorts.find(one => one.key === sort.field) || ({ asc: "", desc: "" })
    readonly property string kind: limit ? limit.kind.type : "tracks"
    spacing: Metrics.gap10
    function bound(changes) { edited(sort, Object.assign({}, limit || { kind: { type: "tracks", value: 100 } }, changes)) }
    function within(n, top) { return Math.max(1, Math.min(top, n)) }

    Flow {
        width: parent.width
        spacing: Metrics.gap8
        Text { height: Metrics.fieldHeightLarge; verticalAlignment: Text.AlignVCenter; text: I18n.tr("Order by", I18n.rev); font.pointSize: Type.body; color: Theme.color.textSecondary }
        SelectField {
            objectName: "smartSort"
            width: SmartTheme.boundWide
            options: bar.sorts.map(one => one.label)
            values: bar.sorts.map(one => one.key)
            value: bar.sort.field
            onPicked: key => bar.edited({ field: key, direction: bar.sort.direction }, bar.limit)
        }
        SelectField {
            objectName: "smartDirection"
            visible: bar.chosen.asc !== ""
            width: SmartTheme.boundWide
            options: [bar.chosen.asc, bar.chosen.desc]
            values: ["asc", "desc"]
            value: bar.sort.direction
            onPicked: key => bar.edited({ field: bar.sort.field, direction: key }, bar.limit)
        }
    }
    Flow {
        width: parent.width
        spacing: Metrics.gap8
        Item {
            width: limited.width; height: Metrics.fieldHeightLarge
            Toggle { id: limited; objectName: "smartLimited"; anchors.verticalCenter: parent.verticalCenter; checked: bar.limit !== null; onToggled: on => on ? bar.bound({}) : bar.edited(bar.sort, null) }
        }
        Text { height: Metrics.fieldHeightLarge; verticalAlignment: Text.AlignVCenter; text: I18n.tr("Limit to", I18n.rev); font.pointSize: Type.body; color: Theme.color.textSecondary }
        SmartNumberField {
            objectName: "smartLimit"
            visible: bar.limit !== null
            value: bar.limit ? bar.limit.kind.value : 100
            onEdited: n => bar.bound({ kind: { type: bar.kind, value: bar.within(n, bar.most[bar.kind]) } })
        }
        SelectField {
            objectName: "smartLimitKind"
            visible: bar.limit !== null
            width: SmartTheme.valueWide / 2 // derived: a word
            options: [I18n.tr("tracks", I18n.rev), I18n.tr("minutes", I18n.rev)]
            values: ["tracks", "minutes"]
            value: bar.kind
            onPicked: key => bar.bound({ kind: { type: key, value: bar.limit.kind.value } })
        }
        Item {
            visible: bar.limit !== null
            width: spread.width; height: Metrics.fieldHeightLarge
            Toggle { id: spread; objectName: "smartSpread"; anchors.verticalCenter: parent.verticalCenter; checked: !!bar.limit && !!bar.limit.max_per_artist; onToggled: on => bar.bound({ max_per_artist: on ? 3 : null }) }
        }
        Text { visible: bar.limit !== null; height: Metrics.fieldHeightLarge; verticalAlignment: Text.AlignVCenter; text: I18n.tr("Most per artist", I18n.rev); font.pointSize: Type.body; color: Theme.color.textSecondary }
        SmartNumberField {
            objectName: "smartPerArtist"
            visible: spread.checked && bar.limit !== null
            value: bar.limit ? bar.limit.max_per_artist || 3 : 3
            onEdited: n => bar.bound({ max_per_artist: bar.within(n, bar.most.per_artist) })
        }
    }
}
