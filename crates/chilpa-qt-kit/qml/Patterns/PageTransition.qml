import QtQuick
import app.chilpa.kit
import "../Theme"
import "../Components"
import "../Primitives"

// I paint the destination acknowledgement before I construct its page.
Item {
    id: transition
    property string route: ""
    property string retainedScreen: ""
    property string componentRoute: ""
    readonly property var requested: componentRoute.split("\u001f")
    readonly property string screen: requested.length > 1 ? requested[1] : ""
    readonly property string routeKey: requested.length > 3 ? requested[3] : ""
    property Component sourceComponent
    property string committedRoute: ""
    property string acknowledgedRoute: ""
    property string phase: "acknowledging"
    readonly property var item: phase === "content" ? (frontA ? first : second).item : null
    property bool frontA: true
    property int generation: 0
    property string pendingRoute: ""
    property Component pendingComponent
    property double requestedAt: 0
    property bool awaitingFrame: false
    property bool awaitingContentFrame: false
    signal acknowledgedFrame(string destination)
    signal preparingRoute()
    LoggingCategory { id: timing; name: "chilpa.nav.timing"; defaultLogLevel: LoggingCategory.Warning }
    PageLifetime { id: lifetime }
    function release(loader) {
        lifetime.cancel(loader)
        loader.sourceComponent = null
    }
    function releaseAll() {
        lifetime.cancel(transition)
        first.sourceComponent = null
        second.sourceComponent = null
    }
    Connections {
        target: Application
        function onAboutToQuit() { transition.releaseAll() }
    }

    function routeKeyOf(loader) { return ((loader?.pageRoute || "").split("\u001f")[3]) || "" }
    function routeIdOf(loader) { return Number((loader?.pageRoute || "").split("\u001f")[2]) || 0 }
    // A page keeps one place per visit, as QBZ keeps one per history entry: its route ends in the
    // visit, and the tab it is in is left out. A page with two views names the one it shows.
    function scrollKeyOf(loader) { const route = loader.pageRoute, scope = loader.item?.scrollScope
        return route.slice(route.indexOf("\u001f") + 1) + (scope ? "\u001f" + scope : "") }

    function request(force) {
        if (!force && phase === "content" && route === committedRoute
                && (frontA ? first : second).sourceComponent === sourceComponent)
            return
        if (phase === "acknowledging" && acknowledgedRoute === route && awaitingFrame)
            return
        const current = frontA ? first : second
        const from = committedRoute.split("\u001f"), to = route.split("\u001f")
        if (!force && phase === "content" && current.item && retainedScreen && from[0] === to[0]
                && from[1] === retainedScreen && to[1] === retainedScreen && current.sourceComponent === sourceComponent) {
            generation += 1
            settleReveal()
            Qt.callLater(retarget, generation)
            return
        }
        if (phase === "content") current.scroll.remember()
        current.scroll.enabled = false
        const focus = transition.Window.window?.activeFocusItem
        for (let ancestor = focus; ancestor; ancestor = ancestor.parent) {
            if (ancestor === current) { focus.focus = false; break }
        }
        generation += 1
        settleSkeleton()
        awaitingContentFrame = false
        acknowledgedRoute = route
        pendingRoute = route
        requestedAt = Date.now()
        phase = "acknowledging"
        awaitingFrame = true
        frameFence.arm(generation * 2)
    }
    onRouteChanged: request()
    onSourceComponentChanged: {
        if (phase === "content" || phase === "loading") request()
    }
    Component.onCompleted: request()

    // I keep a navigation shell while its own content changes. Deferring
    // coalesces the individual route properties published in the same turn.
    function retarget(epoch) {
        if (epoch !== generation || phase !== "content") return
        const current = frontA ? first : second
        componentRoute = route
        if (epoch !== generation) return
        // The shell stays, the place is another visit: the page resets its view before the key moves.
        current.scroll.enabled = false
        current.pageRoute = route
        current.scroll.enabled = true
        current.scroll.restore()
        if (epoch !== generation) return
        current.epoch = epoch
        committedRoute = route
        acknowledgedRoute = route
        pendingRoute = ""
        preparingRoute()
        if (epoch !== generation) return
        awaitingContentFrame = true
        frameFence.arm(epoch * 2 + 1)
    }

    // I retain both trees until the acknowledgement has reached the screen.
    function start() { request() }
    function begin(epoch) {
        if (epoch !== generation || phase !== "acknowledging") return
        phase = "resolving"
        preparingRoute()
        if (epoch !== generation) return
        componentRoute = acknowledgedRoute
        if (epoch !== generation) return
        const current = frontA ? first : second
        const next = frontA ? second : first
        lifetime.cancel(current.item)
        if (current.item?.leaving !== undefined) current.item.leaving = true
        if (epoch !== generation) return
        next.scroll.enabled = false
        release(next)
        next.pageRoute = componentRoute
        next.epoch = epoch
        pendingComponent = sourceComponent
        if (!pendingComponent) { phase = "error"; return }
        phase = "loading"
        next.sourceComponent = pendingComponent
        next.active = true
    }

    function present(next, epoch) {
        if (epoch !== generation || next.epoch !== generation || phase !== "loading"
                || next.sourceComponent !== pendingComponent || !next.item)
            return
        const current = frontA ? first : second
        next.scroll.enabled = true
        settleReveal()
        next.opacity = Motion.reduced ? 1 : 0
        frontA = next === first
        committedRoute = pendingRoute
        if (epoch !== generation) return
        // Before the phase changes, so the skeleton is never hidden at the mount.
        if (!Motion.reduced) retire.restart()
        awaitingContentFrame = true
        phase = "content"
        if (epoch !== generation) return
        next.scroll.restore()
        if (epoch !== generation) return
        pendingRoute = ""
        current.scroll.enabled = false
        release(current)
        if (!Motion.reduced) {
            reveal.restart()
            revealGuard.restart()
        }
        if (epoch !== generation) return
        frameFence.arm(epoch * 2 + 1)
    }

    function settleReveal() {
        revealGuard.stop()
        reveal.stop()
        first.opacity = 1
        second.opacity = 1
        settleSkeleton()
    }

    function settleSkeleton() {
        retire.stop()
        skeleton.opacity = 1
    }

    OpacityAnimator {
        id: reveal
        target: transition.frontA ? first : second
        from: 0
        to: 1
        duration: Motion.page
        easing.type: Easing.OutCubic
    }
    // The skeleton dissolves into the page from the frame the page is
    // mounted, as QBZ retires a placeholder at handover. It runs on the
    // render thread like the reveal: the mount keeps the window's thread
    // busy, and a fade driven from there would hold the bars still behind
    // the arriving page and drop them at once.
    OpacityAnimator {
        id: retire
        target: skeleton
        from: 1
        to: 0
        duration: Motion.handover
    }
    // The reveal only advances while frames are drawn. A page must never
    // stay invisible because they stopped.
    Timer {
        id: revealGuard
        interval: Motion.revealGuard
        onTriggered: transition.settleReveal()
    }
    Connections {
        target: Motion
        function onReducedChanged() { if (Motion.reduced) transition.settleReveal() }
    }

    component PageSlot: Loader {
        id: loader
        property string pageRoute: ""
        property int epoch: -1
        readonly property alias scroll: memory
        anchors.fill: parent
        active: false
        asynchronous: true
        visible: transition.phase === "content" && (transition.frontA ? loader === first : loader === second)
        enabled: visible
        onLoaded: Qt.callLater(transition.present, loader, epoch)
        onStatusChanged: if (status === Loader.Error && epoch === transition.generation) transition.phase = "error"
        ScrollMemory {
            id: memory
            viewport: loader.item && loader.item.contentY !== undefined ? loader.item : loader.item?.scrollView || null
            key: transition.scrollKeyOf(loader)
        }
        // A press, a wheel, a key or the keyboard's focus the user brings to the page ends a place
        // on its way. They only watch: the press, the wheel and the key still reach the page.
        Item { anchors.fill: parent; z: 1; PointHandler { target: null; acceptedButtons: Qt.AllButtons; onActiveChanged: if (active) memory.takeOver() }
            WheelHandler { target: null; blocking: false; onWheel: event => { memory.takeOver(); event.accepted = false } } }
        Keys.onPressed: event => { memory.takeOver(); event.accepted = false }
        Connections { target: loader.Window.window; function onActiveFocusItemChanged() { if (Visit.near(target.activeFocusItem, loader)) memory.takeOver() } }
    }
    PageSlot { id: first }
    PageSlot { id: second }
    FrameFence {
        id: frameFence
        onPresented: token => {
            const epoch = Math.floor(token / 2)
            if (epoch !== transition.generation) return
            if (token % 2) {
                if (transition.phase === "content") transition.awaitingContentFrame = false
                return
            }
            if (!transition.awaitingFrame || transition.phase !== "acknowledging") return
            transition.awaitingFrame = false
            transition.acknowledgedFrame(transition.acknowledgedRoute)
            console.info(timing, "navigation: " + transition.acknowledgedRoute.split("\u001f")[1]
                + " acknowledged in " + (Date.now() - transition.requestedAt) + "ms")
            Qt.callLater(transition.begin, epoch)
        }
    }
    Text {
        anchors.centerIn: parent
        visible: transition.phase === "error"
        text: I18n.tr("Try again", I18n.rev)
        color: Theme.color.textPrimary
        MouseArea { anchors.fill: parent; cursorShape: Qt.PointingHandCursor; onClicked: transition.request() }
    }
    // The skeleton holds the destination's place from the acknowledgement
    // until its page is mounted. Nothing opaque goes under it: the page fades
    // in over the plane's own background, as QBZ's does. An opaque shell
    // there covered the dynamic background for the whole navigation and left
    // in one step when the reveal ended.
    PageSkeleton {
        id: skeleton
        objectName: "acknowledgementSkeleton"
        visible: transition.phase !== "error" && (transition.phase !== "content" || retire.running)
        z: -1
    }
}
