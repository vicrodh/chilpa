import QtQuick
import QtTest
import app.chilpa
import "qrc:/qt/qml/app/chilpa/player/qml/Patterns"
import app.chilpa.controls
import "qrc:/qt/qml/app/chilpa/qml/Patterns"

// The playback options show the loudness normalization aims at under its
// switch, only while it is on, and keep what is chosen there.
TestCase {
    name: "NormalizationTarget"
    when: windowShown
    visible: true
    width: 520
    height: 520

    PlaybackOptions { id: options; x: 20; y: 20 }

    function init() {
        Controls.target = "-14"
        Player.normalizeApplies = true
        Player.normalize = false
    }
    function cleanup() { options.close(); wait(0) }

    function test_the_target_shows_only_while_normalization_is_on() {
        options.open()
        tryCompare(options, "opened", true)
        const target = findChild(options.contentItem, "normalizationTarget")
        verify(!target.visible, "off, there is nothing to aim at")
        Player.normalize = true
        verify(target.visible)
        const field = findChild(target, "normalizationTargetField")
        compare(field.values, ["-11", "-14", "-18"])
        compare(field.value, "-14", "it opens on the target Settings keeps")
    }

    function test_a_target_chosen_there_is_kept() {
        Player.normalize = true
        options.open()
        tryCompare(options, "opened", true)
        const field = findChild(options.contentItem, "normalizationTargetField")
        field.picked("-18")
        compare(Controls.target, "-18")
        compare(field.value, "-18")
        options.close()
        Controls.target = "-11"
        options.open()
        tryCompare(options, "opened", true)
        compare(field.value, "-11", "read again each time it opens")
    }
}
