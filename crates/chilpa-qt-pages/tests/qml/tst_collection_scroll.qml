import QtQuick
import QtTest
import app.chilpa
import app.chilpa.sources
import "../../qml/Screens"
import "../../qml" as PageHosts
import "qrc:/qt/qml/app/chilpa/kit/qml/Patterns" as KitPatterns
import "qrc:/qt/qml/app/chilpa/kit/qml/Primitives" as KitPrimitives

TestCase {
    id: test
    name: "CollectionScroll"
    when: windowShown
    width: 1000; height: 800
    visible: true
    readonly property string source: "fixture native:saved:all"
    Component {
        id: routerFactory
        KitPatterns.PageTransition {
            width: test.width; height: test.height
            sourceComponent: screen === "source" ? collection : emptyPage
            Component { id:collection; PageHosts.NativeSourceHost { source:test.source; presentation:({layout:"collection"}); scrollMemory:parent?.scroll || null } }
            Component { id:emptyPage; Item {} }
        }
    }
    Component { id: pageFactory; SourceCollectionScreen { width:test.width; height:test.height; source:test.source } }
    // What the facade answers a re-read whose first page changed (native_collections/worker.rs):
    // a new generation that knows only that first page, anchored at its start.
    Connections {
        id: facadeRestart
        target: null
        function onCallsChanged() {
            const model=facadeRestart.target, call=model.calls[model.calls.length-1]
            if (call[0] !== "refresh") return
            const state=JSON.parse(model.document)
            model.count=100
            model.document=JSON.stringify(Object.assign(state,{knownCount:100,anchorIndex:0,generation:(state.generation || 1)+1}))
        }
    }
    function init() {
        failOnWarning(/Binding loop detected|Cannot assign|is not a function|ReferenceError|TypeError/)
        facadeRestart.target = null
        KitPrimitives.Visit.kept = ({})
        Sources.pages = ({})
        Sources.revision++
    }
    // Every scroll rule holds for the grid and for the list.
    readonly property var shapes: [{tag:"grid", kinds:["album"]}, {tag:"list", kinds:["track"]}]
    function serve(kinds, extra) {
        Sources.pages[source] = JSON.stringify(Object.assign({layout:"collection", title:"Collection", kinds:kinds, knownCount:1000, anchorIndex:200, items:[]}, extra || {}))
        Sources.revision++
    }
    function offset(page) {
        const view=page.scrollView
        return view.contentY-view.originY+view.topMargin
    }
    function test_pixel_memory_wins_over_a_stale_collection_anchor_data() {
        const rows=[]
        for (const shape of shapes)
            for (const place of [{tag:"first-row", saved:40}, {tag:"scrolled", saved:400}, {tag:"top", saved:0}])
                rows.push({tag:shape.tag+"-"+place.tag, kinds:shape.kinds, saved:place.saved})
        return rows
    }
    function test_pixel_memory_wins_over_a_stale_collection_anchor(data) {
        serve(data.kinds)
        const route="fixture\u001fsource\u001f0\u001fscroll-"+data.tag+"\u001f1"
        // A collection keeps its place per visit, under its route without the tab.
        KitPrimitives.Visit.keep(route.split("\u001f").slice(1).join("\u001f"),data.saved)
        const router=createTemporaryObject(routerFactory,test,{route:route})
        tryCompare(router,"phase","content")
        tryVerify(()=>router.item?.item?.scrollView?.count > 0)
        const page=router.item.item
        tryCompare(page,"restorePending",false)
        wait(100)
        verify(Math.abs(offset(page)-data.saved)<1,"saved pixels must take precedence over the last fetched row: "+offset(page))
        const model=findChild(page,"nativeCollectionModel")
        verify(!model.calls.some(call=>call[0]==="seek" && call[1]>=200),"restoration must not fetch the stale distant window")
    }
    function test_back_restores_pixels_after_the_distant_window_was_cached_data() { return shapes }
    function test_back_restores_pixels_after_the_distant_window_was_cached(data) {
        serve(data.kinds)
        const route="fixture\u001fsource\u001f0\u001fscroll-return"
        const away="fixture\u001fhome\u001f0\u001f"
        const router=createTemporaryObject(routerFactory,test,{route:route})
        tryCompare(router,"phase","content")
        tryVerify(()=>router.item?.item?.scrollView?.count > 0)
        const view=router.item.item.scrollView
        view.contentY=view.originY-view.topMargin+400
        wait(50)
        router.route=away
        tryCompare(router,"committedRoute",away)
        tryCompare(router,"phase","content")
        router.route=route
        tryCompare(router,"committedRoute",route)
        tryCompare(router,"phase","content")
        tryVerify(()=>router.item?.item?.scrollView?.count > 0)
        wait(100)
        verify(Math.abs(offset(router.item.item)-400)<1,"returning must retain pixels after recreating the collection")
    }
    // A plugin's page keeps its place per visit, the last part of its route: as QBZ's library
    // tabs, a new visit starts at the top, and Back returns each visit to where it was left.
    function at(router) { tryCompare(router,"phase","content"); tryVerify(()=>router.item?.item?.scrollView?.count > 0)
        tryCompare(router.item.item,"restorePending",false); wait(100); return offset(router.item.item) }
    function go(router,route) { router.route=route; tryCompare(router,"committedRoute",route); return at(router) }
    function leave(router,route) { router.route=route; tryCompare(router,"committedRoute",route); tryCompare(router,"phase","content") }
    function scrollTo(router,y) { const view=router.item.item.scrollView; view.contentY=view.originY-view.topMargin+y; wait(50) }
    function test_a_new_visit_starts_at_the_top_data() { return shapes }
    function test_a_new_visit_starts_at_the_top(data) {
        serve(data.kinds)
        const place="fixture\u001fsource\u001f0\u001fscroll-anew\u001f", away="fixture\u001fhome\u001f0\u001f"
        KitPrimitives.Visit.keep((place+"1").split("\u001f").slice(1).join("\u001f"),400)
        const router=createTemporaryObject(routerFactory,test,{route:place+"2"})
        verify(Math.abs(at(router))<1,"a new visit opens at the top, not where another visit was left")
        scrollTo(router,300)
        leave(router,away)
        verify(Math.abs(go(router,place+"4"))<1,"opened anew, it is at the top again")
        verify(Math.abs(go(router,place+"2")-300)<1,"Back returns the visit to where it was left")
        verify(router.item.placePerVisit, "a collection asks for one place per visit")
        leave(router,away)
        verify(Math.abs(go(router,place.replace("fixture","moved")+"2")-300)<1,"a tab opened to its left keeps the visit's place")
    }
    // Back over two visits of the same page returns each to its own place.
    function test_back_returns_each_visit_to_its_own_place_data() { return shapes }
    function test_back_returns_each_visit_to_its_own_place(data) {
        serve(data.kinds)
        const place="fixture\u001fsource\u001f0\u001fscroll-twice\u001f", away="fixture\u001falbum\u001f7\u001f"
        const router=createTemporaryObject(routerFactory,test,{route:place+"1"})
        at(router)
        scrollTo(router,400)
        leave(router,away)
        go(router,place+"3")
        scrollTo(router,100)
        leave(router,away)
        verify(Math.abs(go(router,place+"3")-100)<1,"Back to the second visit finds its place")
        leave(router,away)
        verify(Math.abs(go(router,place+"1")-400)<1,"Back to the first visit finds its own place: "+offset(router.item.item))
    }
    // Pinned at the top, the column names are the rows' edge: no row draws under them.
    function test_the_rows_end_at_the_pinned_column_names() {
        serve(["track"],{knownCount:100,anchorIndex:0})
        const page=createTemporaryObject(pageFactory,test)
        tryVerify(()=>page.scrollView.count>0)
        tryCompare(page,"restorePending",false)
        const names=findChild(page,"collectionColumnNames"), view=page.scrollView
        verify(names && names.height>0,"the list shows its column names")
        const clip=findChild(page,"collectionRowsClip")
        verify(clip && clip.clip,"the rows are clipped")
        view.contentY=view.originY-view.topMargin
        wait(50)
        const viewTop=view.mapToItem(page,0,0).y
        compare(clip.mapToItem(page,0,0).y,viewTop,"at rest nothing above the rows is cut")
        view.contentY=view.originY-view.topMargin+1500
        wait(50)
        compare(names.y,0,"scrolled past the header, the names stay at the top")
        const namesBottom=names.mapToItem(page,0,names.height).y
        verify(Math.abs(clip.mapToItem(page,0,0).y-namesBottom)<0.5,"the rows end at the names' bottom edge: "+clip.mapToItem(page,0,0).y+" vs "+namesBottom)
        compare(view.mapToItem(page,0,0).y,viewTop,"pinning moves the rows' edge, not the rows")
        verify(names.color===undefined || names.color.a===0,"the names lay no fill over the page")
        view.contentY=view.originY-view.topMargin
        wait(50)
        compare(clip.mapToItem(page,0,0).y,viewTop,"back at the top, nothing is cut")
    }
    function test_unmanaged_collection_keeps_its_bounded_anchor_fallback_data() { return shapes }
    function test_unmanaged_collection_keeps_its_bounded_anchor_fallback(data) {
        serve(data.kinds,{knownCount:1000000,anchorIndex:800000})
        const page=createTemporaryObject(pageFactory,test)
        const model=findChild(page,"nativeCollectionModel")
        tryVerify(()=>model.calls.some(call=>call[0]==="seek" && call[1]>=799990))
        verify(model.calls.length<10,"restoring a distant anchor must not fetch all earlier rows")
        verify(page.scrollView.contentY>1000000)
    }
    function test_rows_arriving_below_keep_the_scrolled_position_data() { return shapes }
    function test_rows_arriving_below_keep_the_scrolled_position(data) {
        serve(data.kinds,{knownCount:100,anchorIndex:0})
        const page=createTemporaryObject(pageFactory,test)
        tryVerify(()=>page.scrollView.count>0)
        tryCompare(page,"restorePending",false)
        const view=page.scrollView
        view.contentY=view.originY-view.topMargin+1500
        wait(50)
        const model=findChild(page,"nativeCollectionModel")
        model.count=200
        wait(100)
        verify(Math.abs(offset(page)-1500)<1,"the next page of rows must not send the view back to the top: "+offset(page))
    }
    function test_fewer_rows_keep_the_view_on_what_is_there_data() {
        // A page that fails to load publishes no rows at all.
        const rows=[]
        for (const shape of shapes)
            for (const fewer of [{tag:"emptied", count:0}, {tag:"fewer", count:5}])
                rows.push({tag:shape.tag+"-"+fewer.tag, kinds:shape.kinds, count:fewer.count})
        return rows
    }
    function test_fewer_rows_keep_the_view_on_what_is_there(data) {
        serve(data.kinds,{knownCount:100,anchorIndex:0})
        const page=createTemporaryObject(pageFactory,test)
        tryVerify(()=>page.scrollView.count>0)
        tryCompare(page,"restorePending",false)
        const view=page.scrollView
        view.contentY=view.originY-view.topMargin+1500
        wait(50)
        findChild(page,"nativeCollectionModel").count=data.count
        wait(100)
        const start=view.originY-view.topMargin
        const end=Math.max(start,view.originY+view.contentHeight+view.bottomMargin-view.height)
        verify(view.contentY>=start-1 && view.contentY<=end+1,"the view went past the rows there are: "+view.contentY+" of "+start+".."+end)
        if (data.count===0) verify(Math.abs(offset(page))<1,"an emptied collection shows its start, where its header says why: "+offset(page))
    }
    // An open page that shows rows is not read again: a changed first page would restart the
    // collection under the reader. Fresh rows come with the next page change or with Refresh.
    function scrolledAway(kinds,extra) {
        serve(kinds,Object.assign({anchorIndex:0},extra))
        const page=createTemporaryObject(pageFactory,test)
        tryVerify(()=>page.scrollView?.count>0)
        tryCompare(page,"restorePending",false)
        facadeRestart.target=findChild(page,"nativeCollectionModel")
        const view=page.scrollView
        view.contentY=view.originY-view.topMargin+9000
        return page
    }
    function stayed(page,why) {
        verify(Math.abs(offset(page)-9000)<1,"the view stays where the reader left it "+why+": "+offset(page))
        verify(!facadeRestart.target.calls.some(call=>call[0]==="refresh"),"an open page that shows rows is not read again "+why)
    }
    function test_a_syncing_collection_keeps_the_place_it_shows_data() { return shapes }
    function test_a_syncing_collection_keeps_the_place_it_shows(data) {
        const page=scrolledAway(data.kinds,{updating:true,refresh_after_ms:250})
        wait(1000)
        stayed(page,"while its source syncs")
    }
    function test_a_catalog_change_keeps_the_place_it_shows_data() { return shapes }
    function test_a_catalog_change_keeps_the_place_it_shows(data) {
        const page=scrolledAway(data.kinds)
        Sources.revision++
        Library.remoteRev++
        wait(350)
        stayed(page,"when the catalog changes")
    }
    // A page that draws nothing yet still reads again, or the first rows of a sync would never show.
    function test_an_empty_collection_reads_again_on_a_catalog_change() {
        serve(["track"],{knownCount:0,anchorIndex:0,updating:true,request_pending:true})
        const page=createTemporaryObject(pageFactory,test)
        const model=findChild(page,"nativeCollectionModel")
        tryVerify(()=>model.calls.some(call=>call[0]==="open"))
        Sources.revision++
        tryVerify(()=>model.calls.some(call=>call[0]==="refresh"),1000,"an empty page reads again when the catalog changes")
    }
}
