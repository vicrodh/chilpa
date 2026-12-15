pragma Singleton
import QtQuick
QtObject {
    property string sleepLeft: ""
    property int loopState: 0
    property double loopStart: 0
    property double loopEnd: 0
    property int asked: 0
    function refresh() {}
    property bool infinite: false
    function chooseInfinite(on) { infinite = on }
    function sleepIn(minutes) { asked = minutes; sleepLeft = minutes > 0 ? minutes + "m" : "" }
    function markLoop() { loopState = (loopState + 1) % 3 }
    function clearLoop() { loopState = 0 }
    // Whether a close hides to the tray, as a test states it.
    property bool trayClose: false
    property int relabeled: 0
    function closesToTray() { return trayClose }
    function relabelTray() { relabeled++ }
    // Whether quitting asks first, as a test states it, and how often the
    // question's "Don't ask again" was taken.
    property bool askQuit: false
    property int stoppedAsking: 0
    function confirmsQuit() { return askQuit }
    function stopConfirmingQuit() { askQuit = false; stoppedAsking++ }
    // Volume normalization's targets, as the facade lists them.
    property string target: "-14"
    readonly property var targets: ["-11", "-14", "-18"]
    function normalizeTargets() { return JSON.stringify({value: target, values: targets, options: targets.map(value => value + " LUFS")}) }
    function chooseNormalizeTarget(value) { if (targets.indexOf(value) < 0) return false; target = value; return true }
    // The system's own Quit, held back for the interface to decide.
    signal quitAsked()
    property int allowed: 0
    function watchQuit() {}
    function allowQuit() { allowed++ }
}
