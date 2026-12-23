import QtQuick
import "qrc:/qt/qml/app/chilpa/query/qml/Components"
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"

// The column filters over a collection list, as Tracks shows its own
// (TracksScreen.qml:107): the trail of active filters, a line that says how
// much of the collection they ran over, and the checklist a column name or a
// tag opens. It stays while filters are active, even when the copy fails, so
// they can always be removed. Its height is bound, not laid out at the next
// frame, so the list above which it is pinned never places its rows twice.
Item {
    id: bar

    // The page's CollectionFiltering; without one the bar draws nothing.
    property var filtering: null
    // What the checklist measures its height against, as Tracks passes its page.
    property Item viewport: null
    // The gap over the trail, as Tracks leaves it under its tools.
    property real lead: Metrics.gap10
    readonly property var columns: filtering ? filtering.columns : null
    readonly property var copy: filtering ? filtering.copy : null
    readonly property bool shown: !!columns && columns.filtered
    readonly property string status: statusAt(copy ? copy.loaded : 0)
    // The same message with the most rows a copy holds: text or mark is chosen against it, so the
    // choice does not flip as the count gains a digit during a walk.
    readonly property int widestCount: 20000
    readonly property string widest: statusAt(widestCount)
    function statusAt(count) {
        if (!copy || !shown) return ""
        if (copy.error !== "") return said(copy.error)
        if (copy.updating) return I18n.tr("Updating the library…", I18n.rev)
        if (copy.limited) return I18n.tr("Filtering the first {} rows", I18n.rev).replace("{}", String(count))
        if (!copy.complete) return I18n.trCount("Filtering {} loaded row; the rest are still loading",
            "Filtering {} loaded rows; the rest are still loading", count, I18n.rev)
        return ""
    }

    // The copy's messages are fixed English sentences; each is named here so the
    // catalogs carry it. Anything else is shown as it came.
    function said(text) {
        const known = {
            "The collection changed while it was being read.": I18n.tr("The collection changed while it was being read.", I18n.rev),
            "The collection keeps returning the same pages.": I18n.tr("The collection keeps returning the same pages.", I18n.rev),
            "The collection copy was removed while it was being read.": I18n.tr("The collection copy was removed while it was being read.", I18n.rev),
            "The collection could not be read.": I18n.tr("The collection could not be read.", I18n.rev),
            "The collection address is invalid.": I18n.tr("The collection address is invalid.", I18n.rev),
            "The collection copy could not be opened.": I18n.tr("The collection copy could not be opened.", I18n.rev),
            "The collection copy could not be read.": I18n.tr("The collection copy could not be read.", I18n.rev),
            "The selected item is no longer available.": I18n.tr("The selected item is no longer available.", I18n.rev),
            "The source library is still loading. Please try again.": I18n.tr("The source library is still loading. Please try again.", I18n.rev),
            "This column cannot be filtered.": I18n.tr("This column cannot be filtered.", I18n.rev)
        }
        return known[text] ?? text
    }

    // Opens the checklist of `field` under `anchor`, titled as the trail names it.
    function show(field, anchor) {
        if (columns) picker.show(field, names.label(field) || field, columns.filters[field], anchor)
    }

    // The trail keeps the bar's whole width, so the status never changes how its tags wrap, and
    // keeps the mark's room before "Clear filters". The status shows its whole text where the
    // first line leaves room for it, else the mark, which says it on hover; never cut text.
    readonly property int markRoom: Metrics.iconSm + Metrics.gap8
    readonly property int room: trail.reserveEnd - trail.firstLineEnd - Metrics.gap12
    // The mark's room is lost only when a single tag is wider than the trail leaves it (the kit's
    // smallest tag on a page under about 200 px): then nothing shows rather than overlap.
    readonly property string fit: status === "" ? ""
        : Math.ceil(widestMeter.advanceWidth) <= room ? "text"
        : trail.firstLineEnd + Metrics.gap8 <= trail.reserveEnd - Metrics.iconSm ? "mark" : ""
    // A failed copy reads as a failure, as the kit marks one (alertTriangle, statusNegative).
    readonly property bool failed: !!copy && copy.error !== ""
    readonly property color statusColor: failed ? Theme.color.statusNegative : Theme.color.textSecondary

    visible: shown
    // Tracks leaves 10 px over its trail and 12 px under it (TracksScreen.qml:112, :127).
    // The status takes no height of its own, so the rows never move when it goes.
    height: shown ? trail.y + Math.max(trail.height, Metrics.hitMin + Metrics.gap8) + Metrics.gap12 : 0 // derived: the trail's own first line and gap

    TrackFilterNames { id: names }
    TrackFilterTrail {
        id: trail
        objectName: "collectionFilterTrail"
        y: bar.lead
        width: bar.width
        reserve: bar.markRoom
        filters: bar.columns ? bar.columns.filters : ({})
        onEdited: (field, label, anchor) => bar.show(field, anchor)
        onRemoved: field => bar.columns.remove(field)
        onCleared: { picker.close(); bar.columns.clear() }
    }
    TextMetrics { id: widestMeter; font: statusText.font; text: bar.widest }
    // On the trail's first line, the trail's own gap before "Clear filters", centred on the tags.
    Text {
        id: statusText
        objectName: "collectionCopyStatus"
        x: trail.reserveEnd - width
        y: trail.y + Math.round((Metrics.hitMin - height) / 2)
        width: Math.ceil(implicitWidth)
        height: Math.ceil(implicitHeight)
        visible: bar.fit === "text"
        text: bar.status
        textFormat: Text.PlainText
        verticalAlignment: Text.AlignVCenter
        font.pointSize: Type.meta
        color: bar.statusColor
    }
    Icon {
        id: statusMark
        objectName: "collectionCopyStatusMark"
        x: trail.reserveEnd - width
        y: trail.y + Math.round((Metrics.hitMin - height) / 2)
        width: Metrics.iconSm
        height: Metrics.iconSm
        size: Metrics.iconSm
        visible: bar.fit === "mark"
        glyph: bar.failed ? Icons.alertTriangle : Icons.infoCircle
        color: bar.statusColor
        HoverHandler { onHoveredChanged: hovered ? TipState.show(bar.status, statusMark) : TipState.hide(statusMark) }
    }
    TrackColumnFilter {
        id: picker
        model: bar.copy
        contentViewport: bar.viewport
        onApplied: (field, values, labels) => bar.columns.apply(field, values, labels)
    }
}
