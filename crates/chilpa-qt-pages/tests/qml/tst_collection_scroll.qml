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
    function init() {
        failOnWarning(/Binding loop detected|Cannot assign|is not a function|ReferenceError|TypeError/)
        KitPrimitives.Visit.kept = ({})
        Navigation.returning = false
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
        const route="fixture\u001fsource\u001f0\u001fscroll-"+data.tag
        KitPrimitives.Visit.keep(route,data.saved)
        Navigation.returning = true
        const router=createTemporaryObject(routerFactory,test,{route:route})
        tryCompare(router,"phase","content")
        tryVerify(()=>router.item?.item?.scrollView.count > 0)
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
        tryVerify(()=>router.item?.item?.scrollView.count > 0)
        const view=router.item.item.scrollView
        view.contentY=view.originY-view.topMargin+400
        wait(50)
        router.route=away
        tryCompare(router,"committedRoute",away)
        tryCompare(router,"phase","content")
        Navigation.returning = true
        router.route=route
        tryCompare(router,"committedRoute",route)
        tryCompare(router,"phase","content")
        tryVerify(()=>router.item?.item?.scrollView.count > 0)
        wait(100)
        verify(Math.abs(offset(router.item.item)-400)<1,"returning must retain pixels after recreating the collection")
    }
    // As QBZ's library tabs: opened anew (the sidebar, a link) a collection starts at
    // its top; only Back, Forward or another tab return to where it was left.
    function test_a_new_visit_starts_at_the_top_data() { return shapes }
    function test_a_new_visit_starts_at_the_top(data) {
        serve(data.kinds)
        const route="fixture\u001fsource\u001f0\u001fscroll-anew"
        const away="fixture\u001fhome\u001f0\u001f"
        KitPrimitives.Visit.keep(route,400)
        const router=createTemporaryObject(routerFactory,test,{route:route})
        tryCompare(router,"phase","content")
        tryVerify(()=>router.item?.item?.scrollView.count > 0)
        tryCompare(router.item.item,"restorePending",false)
        wait(100)
        verify(Math.abs(offset(router.item.item))<1,"a new visit must open at the top: "+offset(router.item.item))
        // Scrolled, left and opened anew: the top again.
        const view=router.item.item.scrollView
        view.contentY=view.originY-view.topMargin+400
        wait(50)
        router.route=away
        tryCompare(router,"committedRoute",away)
        tryCompare(router,"phase","content")
        router.route=route
        tryCompare(router,"committedRoute",route)
        tryCompare(router,"phase","content")
        tryVerify(()=>router.item?.item?.scrollView.count > 0)
        tryCompare(router.item.item,"restorePending",false)
        wait(100)
        verify(Math.abs(offset(router.item.item))<1,"opening the collection anew must not return to the old place: "+offset(router.item.item))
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
}
