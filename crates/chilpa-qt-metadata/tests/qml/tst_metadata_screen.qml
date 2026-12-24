import QtQuick
import QtTest
import app.chilpa
import app.chilpa.metadata
import "../../qml/Screens"

TestCase {
    name: "MetadataScreen"
    when: windowShown
    visible: true
    width: 1100
    height: 700

    Loader {
        id: host
        anchors.fill: parent
        active: false
        property double pageAlbum: 0
        property string pageKey: ""
        sourceComponent: MetadataScreen { albumId: host.pageAlbum; routeKey: host.pageKey }
    }

    function init() {
        host.active = false
        host.pageAlbum = 0
        host.pageKey = ""
        MetadataEditor.joinedOpened = []
        Navigation.went = []
        MetadataEditor.opened = []
        MetadataEditor.show({ state: "closed", album_id: 0, dirty: false, error: "" })
        Navigation.page = ""
    }

    function test_it_opens_the_record_of_its_route() {
        Navigation.screen = "metadata"
        Navigation.routeId = 7
        host.pageAlbum = 7
        host.active = true
        compare(MetadataEditor.opened, [7])
        Navigation.routeId = 8
        compare(MetadataEditor.opened, [7], "I keep the mounted editor on its own record")
    }

    function test_on_another_route_it_opens_nothing() {
        Navigation.screen = "album"
        Navigation.routeId = 7
        host.active = true
        compare(MetadataEditor.opened, [])
    }

    function test_a_save_that_lands_goes_to_the_record() {
        Navigation.screen = "metadata"
        Navigation.routeId = 7
        host.pageAlbum = 7
        host.active = true
        MetadataEditor.show({ state: "saving", album_id: 7, dirty: true, error: "" })
        MetadataEditor.show({ state: "closed", album_id: 7, dirty: false, error: "" })
        compare(Navigation.page, "album")
        compare(Navigation.selectedId, 7)
    }

    function test_several_records_open_as_one_and_only_once() {
        host.pageKey = "[7,9]"
        host.active = true
        compare(MetadataEditor.joinedOpened, ["[7,9]"])
        compare(MetadataEditor.opened, [])
        host.active = false
        MetadataEditor.show({ state: "ready", album_id: 7, joined: [7,9], dirty: true, error: "" })
        host.active = true
        compare(MetadataEditor.joinedOpened, ["[7,9]"], "what is open already is not asked for again")
    }

    function test_the_first_of_them_alone_is_not_the_join() {
        MetadataEditor.show({ state: "ready", album_id: 7, joined: [], dirty: false, error: "" })
        host.pageKey = "[7,9]"
        host.active = true
        compare(MetadataEditor.joinedOpened, ["[7,9]"])
        host.active = false
        MetadataEditor.show({ state: "ready", album_id: 7, joined: [7,9], dirty: false, error: "" })
        host.pageKey = ""
        host.pageAlbum = 7
        host.active = true
        compare(MetadataEditor.opened, [7])
    }

    function test_discs_left_apart_keep_the_screen_with_the_reason() {
        host.pageKey = "[7,9]"
        host.active = true
        MetadataEditor.show({ state: "saving", album_id: 7, joined: [7,9], dirty: true, error: "" })
        MetadataEditor.show({ state: "closed", album_id: 7, joined: [], dirty: false, error: "They could not be joined." })
        compare(Navigation.page, "")
        host.item.openRecord()
        compare(MetadataEditor.joinedOpened, ["[7,9]", "[7,9]"], "it opens again as the same join")
    }
}
