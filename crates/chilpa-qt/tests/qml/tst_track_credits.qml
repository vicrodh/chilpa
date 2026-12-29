import QtQuick
import QtTest
import app.chilpa
import app.chilpa.kit
import app.chilpa.sources
import "../../qml/Components"

TestCase {
    id: test
    name: "TrackCredits"
    when: windowShown
    visible: true
    width: 1500
    height: 600
    property var document: ({artist_html:'<a href="0">Lead</a>',featured_html:'feat. <a href="1">Guest</a>',composer_html:'<a href="2">Writer</a>',html:'<a href="0">Lead</a> · feat. <a href="1">Guest</a>',links:[
        {name:"Lead",target:"source",key:"fixture native:artist:lead"},
        {name:"Guest",target:"source",key:"fixture native:artist:guest"},
        {name:"Writer",target:"source",key:"fixture native:artist:writer"}]})
    TrackListModel { id: musicModel }
    TrackList { id: list; width: 1450; height: 260; model: musicModel; rich: false; showAlbum: false }
    CreditLine { id: standalone; y: 300; width: 1000; height: 30; credit: "Lead"; trackPath: "fixture:track" }
    function init() {
        Prefs.trackComposers = false
        list.showArtist = true
        Navigation.went = []
        Sources.creditDocuments = {"fixture:track": document}
        musicModel.clear()
        musicModel.append({trackId:-1,rowKind:0,number:1,title:"Track",artist:"Lead",album:"Record",composer:"Writer",credits:JSON.stringify(document),duration:"3:00",plays:0,quality:"FLAC",tier:2,available:true,playing:false,selected:false,headerLabel:"",headerMeta:"",art:"",sourceInfo:"{}",sourceName:""})
        list.rows.forceLayout()
        tryVerify(() => list.rows.itemAtIndex(0)?.creditedTitle !== null && list.rows.itemAtIndex(0)?.creditedTitle !== undefined)
    }
    function cleanup() { Prefs.trackComposers = false; Sources.creditDocuments = ({}) }
    function pointFor(label, target) {
        for (let y = 1; y < label.height; y++)
            for (let x = 1; x < label.width; x++)
                if (label.linkAt(x,y) === target) return Qt.point(x,y)
        fail("missing visible credit link " + target)
        return Qt.point(0,0)
    }
    function clickLink(label, target, surface) {
        // Where the link is; the row is then clicked as it stands, with none yet.
        const row = surface === list ? list.rows.itemAtIndex(0) : null
        if (row) row.linked = true
        const p = pointFor(label,target)
        if (row) row.linked = false
        const at = label.mapToItem(surface,p.x,p.y)
        mouseClick(surface,at.x,at.y)
    }
    function test_featured_is_visible_by_the_title_and_composer_is_opt_in() {
        const title = findChild(list.rows.itemAtIndex(0),"titleCredit")
        verify(title.text.includes("Guest"))
        verify(!title.text.includes("Writer"))
        clickLink(title,"1",list)
        compare(Navigation.went,["source","fixture native:artist:guest"])
        Prefs.trackComposers = true
        verify(title.text.includes("Writer"))
        verify(!title.text.includes("Composer:"), "the name stands alone, with no label")
        verify(title.contentWidth <= title.width + 1 || title.clip, "the credit stays inside its column or is cut there")
        list.rows.itemAtIndex(0).linked = true
        verify(title.textFormat === Text.RichText)
        verify(title.text.includes("color:"), "each anchor carries the row's color, not Qt's link color")
        clickLink(title,"2",list)
        compare(Navigation.went,["source","fixture native:artist:writer"])
    }
    function test_names_look_the_same_before_the_pointer_brings_their_links() {
        Prefs.trackComposers = true
        const row = list.rows.itemAtIndex(0), title = findChild(row, "titleCredit"), artist = findChild(row, "trackPerformingArtists")
        for (const label of [title, artist]) {
            compare(label.textFormat, Text.PlainText)
            verify(!label.text.includes("<"), label.text)
        }
        waitForRendering(list)
        const before = grabImage(row)
        verify(row.creditAt(list, 0, 0) === null)
        for (const label of [title, artist]) compare(label.textFormat, Text.RichText)
        waitForRendering(list)
        verify(grabImage(row).equals(before), "the links change nothing that is seen")
        list.showArtist = false
        compare(artist.text, "", "a column that is not shown lays out nothing")
    }
    function test_album_without_artist_column_keeps_featured_link_by_title() {
        list.showArtist = false
        const title = findChild(list.rows.itemAtIndex(0),"titleCredit")
        verify(title.text.includes("Guest"))
        clickLink(title,"1",list)
        compare(Navigation.went,["source","fixture native:artist:guest"])
    }
    function test_each_primary_and_featured_artist_has_its_own_destination() {
        clickLink(findChild(list.rows.itemAtIndex(0),"trackPerformingArtists"),"0",list)
        compare(Navigation.went,["source","fixture native:artist:lead"])
        clickLink(standalone,"1",standalone)
        compare(Navigation.went,["source","fixture native:artist:guest"])
        clickLink(standalone,"0",standalone)
        compare(Navigation.went,["source","fixture native:artist:lead"])
    }
}
