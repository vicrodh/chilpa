import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.wizard
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "../../qml/Components"

// The wizard opens with its document and starts over on every open; each
// step's Next waits for what QBZ's waits for; entering the DACs finds them
// and entering the review writes the files; the read-back shows its check.
TestCase {
    id: test
    name: "HifiWizard"
    when: windowShown
    visible: true
    width: 900
    height: 800

    HifiWizardModal { id: modal }

    function show(doc) {
        HifiWizard.doc = JSON.stringify(Object.assign({ open: true, openSeq: 1 }, doc))
        tryCompare(modal, "visible", true)
        waitForRendering(modal.contentItem)
    }
    function press(name) {
        mouseClick(child(name))
        waitForRendering(modal.contentItem)
    }
    function child(name) { return findChild(modal.contentItem, name) }
    // A step that just showed is placed on the next polish.
    function goTo(step) {
        modal.step = step
        waitForRendering(modal.contentItem)
    }

    function cleanup() {
        HifiWizard.doc = "{}"
        HifiWizard.asked = []
        tryCompare(modal, "visible", false)
    }

    Component { id: hostFactory; HifiWizardHost {} }
    function test_the_window_builds_it_on_the_first_ask() {
        const host = createTemporaryObject(hostFactory, test)
        const place = findChild(host, "wizardPlace")
        HifiWizard.doc = JSON.stringify({ open: false, openSeq: 0 })
        compare(place.item, null)
        HifiWizard.doc = JSON.stringify({ open: true, openSeq: 1 })
        tryVerify(() => place.item !== null && place.item.opened)
        HifiWizard.doc = JSON.stringify({ open: false, openSeq: 1 })
        tryVerify(() => !place.item.visible)
        HifiWizard.doc = JSON.stringify({ open: true, openSeq: 2 })
        tryVerify(() => place.item.opened)
    }
    function test_a_wizard_already_asked_for_opens_with_the_window() {
        HifiWizard.doc = JSON.stringify({ open: true, openSeq: 1 })
        const host = createTemporaryObject(hostFactory, test)
        tryVerify(() => findChild(host, "wizardPlace").item?.opened === true)
    }

    function test_the_terms_open_the_start_and_entering_the_dacs_finds_them() {
        show({})
        compare(modal.step, 0)
        verify(!child("wizardPrimary").enabled, "the terms first")
        compare(child("wizardPrimary").glyph, "", "Start is no Next")
        press("wizardAccept")
        verify(child("wizardPrimary").enabled)
        press("wizardPrimary")
        compare(modal.step, 1)
        compare(child("wizardPrimary").glyph, Lucide.circleArrowRight)
        verify(child("wizardPrimary").glyphAfter)
        compare(child("wizardBack").glyph, Lucide.circleArrowLeft)
        press("wizardPrimary")
        compare(modal.step, 2)
        compare(HifiWizard.asked, ["runDetect:"])
        verify(!child("wizardPrimary").enabled, "no DAC chosen yet")
    }

    function test_a_chosen_dac_writes_the_files_and_the_review_waits_for_its_boxes() {
        show({ candidates: [{ id: "alsa_output.usb-x", description: "DAC", checked: false }], hasEnumeration: true })
        goTo(2)
        mouseClick(child("wizardDac0"))
        compare(HifiWizard.asked, ["toggleDac:0"])
        HifiWizard.doc = JSON.stringify({ open: true, openSeq: 1, anyDacSelected: true, candidates: [{ id: "alsa_output.usb-x", checked: true }] })
        verify(child("wizardPrimary").enabled)
        press("wizardPrimary")
        compare(modal.step, 3)
        verify(HifiWizard.asked.indexOf("genConfigs:") >= 0)
        verify(!child("wizardPrimary").enabled)
        for (const box of ["wizardBackup", "wizardConfigured", "wizardRestarted"])
            press(box)
        verify(child("wizardPrimary").enabled, "the three boxes")
    }

    function test_the_manual_entry_hides_until_asked_unless_nothing_was_found() {
        show({ hasEnumeration: true })
        goTo(2)
        verify(!child("wizardManual").visible)
        mouseClick(child("wizardManualToggle"))
        waitForRendering(modal.contentItem)
        verify(child("wizardManual").visible)
        HifiWizard.doc = JSON.stringify({ open: true, openSeq: 1, hasEnumeration: false })
        modal.showManual = false
        verify(child("wizardManual").visible, "open when nothing was found")
    }

    function test_the_read_back_checks_a_matching_rate() {
        show({ testPlaying: true, testTracks: ["16-bit / 44.1 kHz — Song"], testRequestedLabel: "Chilpa requesting 96 kHz · 24-bit", testNegotiatedLabel: "DAC: 96 kHz · S32_LE · 2 ch", testRateMatched: true })
        goTo(4)
        verify(child("wizardReadback").visible)
        verify(child("wizardMatched").visible)
        mouseClick(child("wizardTrack0"))
        verify(HifiWizard.asked.indexOf("testPlayIndex:0") >= 0, "a row jumps to its track while the test plays")
        mouseClick(child("wizardPlay"))
        verify(HifiWizard.asked.indexOf("stopTest:") >= 0)
    }

    function test_an_earlier_run_s_files_come_with_the_way_to_switch_them_off() {
        show({ installed: false, undoCmd: "undo" })
        verify(!child("wizardInstalled").visible, "nothing to undo on a clean machine")
        HifiWizard.doc = JSON.stringify({ open: true, openSeq: 1, installed: true, undoCmd: "undo" })
        tryCompare(child("wizardInstalled"), "visible", true)
        compare(child("wizardInstalledUndo").command, "undo")
    }

    // The review switches an earlier run's files off before it writes, and
    // holds no undo: pasted in order, it would take back what was applied.
    function test_the_review_clears_an_earlier_run_and_the_end_offers_the_undo() {
        show({ undoCmd: "undo", switchOffCmd: "off", dacConfigs: [{ name: "DAC", expanded: true, pipewireConf: "a", pulseConf: "b", wireplumberConf: "c", ratesAssumed: false }] })
        goTo(3)
        compare(child("wizardSwitchOff").command, "off")
        verify(child("wizardSwitchOff").y < child("wizardConfigured").y, "before the files are written")
        compare(child("wizardUndo"), null)
        verify(child("wizardSinkFile0").visible)
        verify(!child("wizardRatesAssumed0").visible)
        goTo(5)
        verify(child("wizardDoneUndo").visible)
        compare(child("wizardDoneUndo").command, "undo")
    }

    function test_assumed_rates_offer_no_sink_file_and_say_so() {
        show({ dacConfigs: [{ name: "DAC", expanded: true, pipewireConf: "a", pulseConf: "b", wireplumberConf: "", ratesAssumed: true }] })
        goTo(3)
        verify(!child("wizardSinkFile0").visible)
        verify(child("wizardRatesAssumed0").visible)
    }

    function test_every_open_starts_over_and_closing_only_hides() {
        show({})
        modal.step = 3
        modal.welcomeConfirmed = true
        HifiWizard.doc = JSON.stringify({ open: true, openSeq: 2 })
        compare(modal.step, 0)
        verify(!modal.welcomeConfirmed)
        mouseClick(child("wizardClose"))
        tryCompare(modal, "visible", false)
        compare(HifiWizard.asked, ["close:"])
    }
}
