import QtQuick
import QtTest
import app.chilpa
import app.chilpa.controls
import "../../qml/Patterns"

TestCase {
    name: "CastOutputMenu"
    when: windowShown
    visible: true
    width: 960
    height: 600
    Item { id: anchor; x: 900; y: 550; width: 28; height: 28; signal clicked(); onClicked: picker.show(this) }
    CastPicker { id: picker }

    function init() {
        Cast.active = false
        Cast.nextActive = null
        Cast.selected = ""
        Cast.disconnected = false
        Cast.snapshot = JSON.stringify({ entries: picker.previewEntries, footer: picker.previewFooter })
    }
    function cleanup() { picker.close(); wait(0) }
    function entry(action) {
        for (const item of picker.entryItems)
            if (item.entry !== undefined && item.entry.act === action) return item
        return null
    }
    function test_groups_width_anchor_and_device_dispatch() {
        anchor.clicked()
        tryCompare(picker, "opened", true)
        compare(Cast.picking, true)
        compare(picker.width, 270)
        verify(picker.y + picker.height <= anchor.y)
        verify(picker.x + picker.width <= width)
        compare(picker.entries[2].text, "Chromecast")
        compare(picker.entries[5].text, "DLNA / UPnP")
        const row = entry("connect")
        verify(row.width > 240)
        waitForRendering(row)
        mouseClick(row, row.width / 2, row.height / 2)
        compare(Cast.selected, "living")
        tryCompare(picker, "visible", false)
        compare(Cast.picking, false)
    }
    // Placed by its height before its first opening, with no row built yet.
    Component { id: freshPicker; CastPicker {} }
    function test_a_first_opening_stands_over_its_button() {
        const fresh = createTemporaryObject(freshPicker, this)
        fresh.show(anchor)
        tryCompare(fresh, "opened", true)
        waitForRendering(fresh.contentItem)
        const top = anchor.mapToItem(fresh.parent, 0, 0).y
        const gap = top - (fresh.y + fresh.height)
        verify(gap >= 0 && gap <= 20, "the gap over the button is " + gap)
        fresh.close()
    }
    function test_local_output_disconnects() {
        picker.show(anchor)
        tryCompare(picker, "opened", true)
        const row = entry("local")
        waitForRendering(row)
        mouseClick(row, row.width / 2, row.height / 2)
        compare(Cast.disconnected, true)
        tryCompare(picker, "visible", false)
    }
    function test_fixed_details_footer_does_not_select_or_disconnect_a_renderer() {
        picker.show(anchor)
        tryCompare(picker,"opened",true)
        const footer = findChild(picker.contentItem,"menuFooter0")
        verify(footer !== null)
        footer.forceActiveFocus()
        keyClick(Qt.Key_Return)
        tryCompare(picker,"opened",false)
        compare(AudioOutput.shown,true)
        compare(AudioOutput.tab,"equipment")
        compare(Cast.selected,"")
        compare(Cast.disconnected,false)
        AudioOutput.close()
    }
    function test_an_address_typed_by_hand_is_asked_and_the_menu_comes_back() {
        Cast.acts = []
        Cast.snapshot = JSON.stringify({ entries: [{ act: "address", text: "Add manually", types: [{ id: "upnp", name: "DLNA / UPnP", hint: "Renderer hint", example: "192.0.2.1" }, { id: "bluos", name: "BluOS", hint: "Player hint", example: "192.0.2.2" }] }], footer: [] })
        picker.show(anchor)
        tryCompare(picker, "opened", true)
        const row = entry("address")
        waitForRendering(row)
        mouseClick(row, row.width / 2, row.height / 2)
        let dialog = null
        tryVerify(() => { dialog = findChild(picker, "castAddress"); return dialog !== null && dialog.opened })
        compare(Cast.acts.length, 0)
        const add = findChild(dialog.contentItem, "castAddressAdd")
        verify(!add.enabled, "nothing was typed")
        for (const key of " 192.0.2.7") keyClick(key)
        verify(add.enabled)
        keyClick(Qt.Key_Return)
        compare(Cast.acts, [["add-address", "upnp", "192.0.2.7"]])
        tryCompare(dialog, "visible", false)
        tryCompare(picker, "opened", true)
        // The type is chosen in the same dialog, and is kept for the next one.
        mouseClick(entry("address"), 10, 10)
        tryVerify(() => dialog.opened)
        const type = findChild(dialog.contentItem, "castAddressType"), field = findChild(dialog.contentItem, "castAddressField")
        compare(type.options, ["DLNA / UPnP", "BluOS"])
        compare(type.value, "upnp")
        compare(field.placeholder, "192.0.2.1")
        type.picked("bluos")
        compare(type.value, "bluos")
        compare(field.placeholder, "192.0.2.2")
        compare(field.text, "", "nothing is left of the last address")
        for (const key of "192.0.2.8") keyClick(key)
        keyClick(Qt.Key_Return)
        compare(Cast.acts[1], ["add-address", "bluos", "192.0.2.8"])
    }
    function test_long_list_stays_in_overlay_and_scrolls() {
        const entries = picker.previewEntries.slice()
        for (let i = 0; i < 30; ++i)
            entries.push({ act: "connect", id: "extra" + i, text: "Renderer " + i, detail: "Network receiver" })
        Cast.snapshot = JSON.stringify({ entries: entries, footer: picker.previewFooter })
        picker.show(anchor)
        tryCompare(picker, "opened", true)
        verify(picker.y >= 10)
        verify(picker.y + picker.height <= height - 10)
        tryVerify(() => picker.contentItem.contentHeight > picker.contentItem.height)
        picker.contentItem.contentY = picker.contentItem.contentHeight - picker.contentItem.height
        wait(0)
        verify(picker.contentItem.contentY > 0)
    }
}
