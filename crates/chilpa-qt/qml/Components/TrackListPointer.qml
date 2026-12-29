import QtQuick
import app.chilpa
import app.chilpa.kit
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives"
import "qrc:/qt/qml/app/chilpa/drag/qml/Primitives"

// Hover and clicks are resolved once for the whole list, and again a turn after the rows change under a still pointer, in place too.
MouseArea {
    id: pointer

    property Item pointed: null
    readonly property var shape: rows && host ? [rows.contentHeight, host.rowsRev, pointed && [pointed.trackId, pointed.sourceName, pointed.sourceBadge, pointed.available, pointed.header]] : []
    onShapeChanged: again.start()
    Timer { id: again; interval: 0; onTriggered: pointer.track() }
    function scrolled() { if (!again.running) track() } // a scroll step whose layout asked for a look a turn later leaves it to that one
    property Item host
    property ListView rows
    property TrackColumns cols
    property TrackMenu menu
    property QueueMenu groupMenu
    property CreditLine measure
    cursorShape: dragging ? (carry.ghost && carry.ghost.refusal !== "" ? Qt.ForbiddenCursor : Qt.ClosedHandCursor) : Qt.PointingHandCursor

    property Item sourceTip: null
    Component.onDestruction: if (sourceTip) TipState.hide(sourceTip)

    property bool pressedRating: false
    readonly property alias pressedRow: carry.pressedRow
    readonly property alias dragging: carry.dragging
    readonly property alias drag: carry
    TrackDrag { id: carry; model: pointer.host ? pointer.host.model : null; reorderable: !!pointer.host && pointer.host.reorderable; onLifted: take(pressedRow) }
    TrackDragOverlay {
        parent: pointer.host
        anchors.fill: parent
        pointer: pointer
        rows: pointer.rows
        cols: pointer.cols
        several: I18n.trCount("{} track", "{} tracks", carry.count, I18n.rev)
    }
    // Where what is dragged would land: on that row, after it when it comes
    // from above and before it when it comes from below.
    readonly property int dropRow: dragging && host.reorderable && containsMouse ? rowAt(mouseY) : -1
    readonly property bool dropAfter: dropRow > pressedRow

    // The inline header and footer own their controls. Only track rows receive
    // this handler; their coordinates include the visible part of the header.
    readonly property real headerInset: rows && rows.headerItem
        ? Math.max(0, Math.min(rows.height, rows.headerItem.y + rows.headerItem.height - rows.contentY)) : 0
    anchors.bottomMargin: rows && rows.footerItem ? Math.max(0, Math.min(rows.height, rows.height - (rows.footerItem.y - rows.contentY))) : 0
    anchors.topMargin: headerInset
    function contentY(y) { return y + headerInset + rows.contentY }

    hoverEnabled: true
    onWheel: (wheel) => { host.userScrollStarted(); wheel.accepted = false }
    preventStealing: carry.holding
    acceptedButtons: Qt.LeftButton | Qt.RightButton

    function rowAt(y) { return rows.indexAt(Metrics.gap2, contentY(y)) }
    function track() {
        rows.hovered = containsMouse ? rowAt(mouseY) : -1
        rows.artistHovered = containsMouse && onArtist(rows.hovered, mouseX, mouseY) ? rows.hovered : -1
        rows.albumHovered = containsMouse && onAlbum(rows.hovered, mouseX, mouseY) ? rows.hovered : -1
        const pending = again.running, item = pointed = rows.hovered >= 0 ? rows.itemAtIndex(rows.hovered) : null
        if (!pending) again.stop() // the row it points at now was read with it: one look a scroll step
        const group = item && item.header && containsMouse ? groupActionAt(rows.hovered, mouseX, mouseY) : 0
        const badge = group > 0 ? item.groupActionArea : item && !item.header && cols.sourceWidth > 0 && mouseX >= cols.sourceX && mouseX < cols.sourceX + cols.sourceWidth ? item.sourceBadge : null
        if (sourceTip && sourceTip !== badge) TipState.hide(sourceTip)
        sourceTip = badge
        if (group > 0) TipState.show([I18n.tr("Play this group", I18n.rev), I18n.tr("Shuffle", I18n.rev), I18n.tr("Queue this group", I18n.rev)][group - 1], badge, group)
        else if (badge) TipState.show(item.sourceName, badge, item.trackId)
        rows.ratingHovered = ratingAt(rows.hovered, mouseX, mouseY)
        rows.actionHovered = containsMouse ? (group || actionAt(rows.hovered, mouseX, mouseY)) : 0
        rows.moveHovered = containsMouse ? moveAt(rows.hovered, mouseX, mouseY) : 0
    }
    // The arrow at that point of a row kept in its own order: before the
    // number, one over the other in a rich row and side by side in a
    // compact one.
    function moveAt(row, x, y) {
        const item = cols.reorder && row >= 0 ? rows.itemAtIndex(row) : null
        const left = item ? x - item.x - cols.moveX : -1
        if (!item || item.header || !item.available || left < 0 || left >= cols.move)
            return 0
        if (!cols.rich)
            return left < Metrics.moveCellCompact ? 1 : 2
        const cell = Math.floor((contentY(y) - item.y - item.height / 2) / Metrics.moveCell)
        return cell === -1 ? 1 : cell === 0 ? 2 : 0
    }
    function move(row, x, y) {
        const arrow = moveAt(row, x, y)
        if (arrow > 0) host.model.moveInPlaylist(row, arrow === 1 ? -1 : 1)
        return arrow > 0
    }
    function actionAt(row, x, y) {
        const item = row >= 0 ? rows.itemAtIndex(row) : null
        return item && item.end ? item.end.actionAt(x - item.x - item.end.x, contentY(y) - item.y) : 0
    }
    function groupActionAt(row, x, y) {
        const item = row >= 0 ? rows.itemAtIndex(row) : null
        return item ? item.groupActionAt(pointer, x, y) : 0
    }
    function ratingAt(row, x, y) {
        const item = row >= 0 ? rows.itemAtIndex(row) : null
        return item ? item.ratingAt(x - item.x, contentY(y) - item.y) : 0
    }
    // Whether the pointer is on the row's artist: its own column in
    // compact rows, the line under the title in rich ones. Worked out
    // here, once for the list, and not by a handler on every row.
    function onArtist(row, x, y) {
        const item = row >= 0 ? rows.itemAtIndex(row) : null
        return !!item && !item.header && item.artist !== "" && host.model.canGo(row, "artist") && item.containsArtist(x - item.x, contentY(y) - item.y)
    }

    function onAlbum(row, x, y) {
        const item = row >= 0 ? rows.itemAtIndex(row) : null
        return !!item && !item.header && item.album !== "" && host.model.canGo(row, "album") && item.containsLabel(pointer, item.albumText, x, y)
    }
    function onHeaderComposer(item, x, y) {
        return item && item.headerWork && item.headerComposerTarget !== "" && item.containsLabel(pointer, item.headerComposerLabel, x, y)
    }

    function creditAt(row, x, y) {
        const item = row >= 0 ? rows.itemAtIndex(row) : null
        return item && item.available ? item.creditAt(pointer, x, y) : null
    }

    onPressed: (mouse) => {
        if (mouse.button === Qt.LeftButton && host.reorderable) host.userScrollStarted()
        carry.dropped = false
        pressedRating = ratingAt(rowAt(mouse.y), mouse.x, mouse.y) > 0
        const pressed = rows.itemAtIndex(rowAt(mouse.y))
        const onAction = actionAt(rowAt(mouse.y), mouse.x, mouse.y) > 0 || moveAt(rowAt(mouse.y), mouse.x, mouse.y) > 0
        if (mouse.button === Qt.LeftButton && !pressedRating && !onAction && pressed && !pressed.header && pressed.available)
            carry.press(rowAt(mouse.y), mouse.x, mouse.y, pressed.title, [pressed.artist, pressed.album], pressed.selected ? Math.max(1, host.model.selectedCount) : 1)
    }
    onPositionChanged: (mouse) => { track(); carry.move(mouse.x, mouse.y) }
    onReleased: (mouse) => carry.release(mouse.x >= 0 && mouse.x <= width && mouse.y >= 0 && mouse.y <= height ? rowAt(mouse.y) : -1)
    onCanceled: carry.reset()
    onContainsMouseChanged: track()
    onClicked: (mouse) => {
        const row = rowAt(mouse.y), header = rows.itemAtIndex(row)
        // A slot whose track left the list takes no click: no cursor, selection or menu.
        if (row < 0 || carry.dropped || !header || header.headerRule || !header.header && !host.model.isTrack(row))
            return
        const groupAction = groupActionAt(row, mouse.x, mouse.y)
        if (mouse.button === Qt.LeftButton && groupAction > 0) {
            if (groupAction === 3) {
                const at = header.groupActionArea.mapToItem(host, 0, header.groupActionArea.height + Metrics.gap4)
                groupMenu.showGroup(row, header.headerLabel, host.width - Metrics.menuWidth - Metrics.gap10, at.y)
            } else host.model.groupAction(row, groupAction === 1 ? "play" : "shuffle", header.headerLabel)
            return
        }
        const credit = mouse.button === Qt.LeftButton && !host.selectionMode && !(mouse.modifiers & (Qt.ControlModifier | Qt.MetaModifier | Qt.ShiftModifier)) ? creditAt(row, mouse.x, mouse.y) : null
        if (credit) { Navigation.goKey(credit.target, credit.key); return }
        if (mouse.button === Qt.LeftButton && onHeaderComposer(header, mouse.x, mouse.y)) {
            const target = header.headerComposerTarget
            if (target.startsWith("composer:")) Navigation.goKey("composers", JSON.stringify({kind: "composer", name: target.slice(9)}))
            else Navigation.goKey(target.startsWith("artist:") ? "artist" : "source", target.startsWith("artist:") ? target.slice(7) : target)
            return
        }
        if (mouse.button === Qt.RightButton) {
            host.model.select(row, 4)
            menu.show(row, mouse.x, rows.y + headerInset + mouse.y)
            return
        }
        if (move(row, mouse.x, mouse.y))
            return
        const action = actionAt(row, mouse.x, mouse.y)
        if (action === 2) {
            const at = rows.itemAtIndex(row).end.menuPoint(host)
            host.model.select(row, 4)
            menu.show(row, at.x, at.y)
        }
        if (action > 0) // 3 is the screen's own, or takes the row out of a list that allows it
            return action === 3 && host.rowAction ? host.rowActed(row) : action === 3 ? host.model.listAction("remove", row, -1) : rows.itemAtIndex(row).end.act()
        const star = ratingAt(row, mouse.x, mouse.y)
        if (pressedRating && star === 0)
            return
        if (star > 0) {
            const item = rows.itemAtIndex(row)
            Ratings.rate("track", item.trackId, item.rating === star ? 0 : star)
            return
        }
        const toggle = host.selectionMode || (mouse.modifiers & Qt.ControlModifier) || (mouse.modifiers & Qt.MetaModifier)
        if (!toggle && !(mouse.modifiers & Qt.ShiftModifier) && onArtist(row, mouse.x, mouse.y)) {
            const label = rows.itemAtIndex(row).artistLabel
            measure.font = label.font
            measure.credit = host.model.creditOf(row)
            host.model.go(row, "artist:" + measure.placeAt(label.mapFromItem(pointer, mouse.x, mouse.y).x))
            return
        }
        if (!toggle && !(mouse.modifiers & Qt.ShiftModifier) && onAlbum(row, mouse.x, mouse.y)) {
            host.model.go(row, "album")
            return
        }
        host.cursorRow = row
        host.forceActiveFocus()
        host.model.select(row, (toggle ? 1 : 0) | (mouse.modifiers & Qt.ShiftModifier ? 2 : 0))
    }
    onDoubleClicked: (mouse) => {
        const row = rowAt(mouse.y)
        const header = row >= 0 ? rows.itemAtIndex(row) : null
        if (!header || !header.header && !host.model.isTrack(row) || groupActionAt(row, mouse.x, mouse.y) || onHeaderComposer(header, mouse.x, mouse.y))
            return
        if (header.headerRule) return
        if (creditAt(row, mouse.x, mouse.y) || onAlbum(row, mouse.x, mouse.y) || onArtist(row, mouse.x, mouse.y))
            return
        // A second quick press on an arrow is one more step, not a play.
        if (row >= 0 && mouse.button === Qt.LeftButton && move(row, mouse.x, mouse.y))
            return
        if (row >= 0 && mouse.button === Qt.LeftButton && !pressedRating && !ratingAt(row, mouse.x, mouse.y) && !actionAt(row, mouse.x, mouse.y))
            host.model.play(row)
    }
}
