import QtQuick
import QtTest
import app.chilpa.about
import "qrc:/qt/qml/app/chilpa/about/qml/Patterns"
import "qrc:/qt/qml/app/chilpa/about/qml/Components"

TestCase {
    id: test
    name: "Developers"
    when: windowShown
    visible: true
    width: 960
    height: 600
    property int backgroundClicks: 0
    MouseArea { anchors.fill: parent; onClicked: test.backgroundClicks++ }
    DeveloperSettings { id: panel; width: 650; height: 500; active: true }
    DeveloperLogDialog { id: logs }
    DeveloperReportDialog { id: report }
    SignalSpy { id: castSpy; target: panel; signalName: "castRequested" }
    function init() {
        test.width=960; test.height=600; panel.active=true; panel.expanded=false
        Developers.release(); Developers.refreshed=0; Developers.logsRefreshed=0; Developers.copied=0; Developers.uploadedUrl=""; Developers.uploads=0; Developers.bundled=0; Developers.allCopied=0; Developers.urlCopied=0
        backgroundClicks=0; castSpy.clear()
    }
    function cleanup() { logs.close(); report.close(); panel.active=false; tryCompare(logs,"visible",false); tryCompare(report,"visible",false) }
    function click(item) { waitForRendering(item); mouseClick(item) }
    function test_diagnostics_are_manual_and_leave_no_closed_document() {
        compare(Developers.refreshed,0)
        click(findChild(panel,"developerDiagnostics"))
        compare(Developers.refreshed,1)
        click(findChild(panel,"developerRefreshDiagnostics"))
        compare(Developers.refreshed,2)
        click(findChild(panel,"developerScanCast"))
        compare(castSpy.count,1)
        wait(300); compare(Developers.refreshed,2)
        panel.active=false
        compare(Developers.diagnostics,"")
        compare(Developers.logs,"")
        compare(Developers.review,"")
    }
    function test_log_snapshot_virtualizes_and_releases_on_close() {
        logs.open(); tryCompare(logs,"opened",true)
        const list=findChild(logs.contentItem,"developerLogList")
        verify(list.height>0)
        compare(list.count,512)
        verify(list.contentItem.children.length<512)
        compare(Developers.logsRefreshed,1)
        wait(300); compare(Developers.logsRefreshed,1)
        logs.advanced=true
        click(findChild(logs.contentItem,"developerRefreshLogs"))
        compare(Developers.logsRefreshed,2)
        test.height=400
        tryVerify(()=>logs.height<=test.height)
        verify(list.height>0)
        mouseClick(test,955,395)
        compare(backgroundClicks,0)
        tryCompare(logs,"visible",false)
        compare(Developers.logs,"")
    }
    function test_the_log_viewer_opens_on_its_two_buttons_and_closes_with_its_x() {
        logs.open(); tryCompare(logs,"opened",true)
        compare(logs.advanced,false)
        verify(findChild(logs.contentItem,"developerCopyAll").visible)
        verify(findChild(logs.contentItem,"developerUploadBundle").visible)
        verify(!findChild(logs.contentItem,"developerRefreshLogs").visible, "the controls open closed")
        verify(!findChild(logs.contentItem,"developerClearLogs").visible, "Clear waits behind the disclosure")
        click(findChild(logs.contentItem,"developerLogOptions"))
        verify(logs.advanced)
        verify(findChild(logs.contentItem,"developerClearLogs").visible)
        click(findChild(logs.contentItem,"developerLogClose"))
        tryCompare(logs,"visible",false)
    }
    function test_the_log_viewer_copies_uploads_and_follows_only_when_asked() {
        logs.open(); tryCompare(logs,"opened",true)
        verify(!findChild(logs.contentItem,"developerCopyBundle").visible, "the bundle waits behind the disclosure")
        click(findChild(logs.contentItem,"developerCopyAll")); compare(Developers.allCopied,1)
        logs.advanced=true
        const review=findChild(logs,"developerReview")
        click(findChild(logs.contentItem,"developerCopyBundle")); tryCompare(review,"opened",true)
        compare(Developers.bundled,1); compare(Developers.copied,0,"nothing is copied before it is on screen")
        click(findChild(review.contentItem,"developerCopyReport")); compare(Developers.copied,1)
        click(findChild(review.contentItem,"developerCloseReport")); tryCompare(review,"visible",false)
        verify(!findChild(logs.contentItem,"developerUploadedUrl").visible)
        click(findChild(logs.contentItem,"developerUploadBundle")); tryCompare(review,"opened",true)
        compare(Developers.uploads,0,"nothing is uploaded before it is on screen")
        const shown=findChild(review.contentItem,"developerReviewedReport").text
        verify(shown.length>0)
        verify(findChild(review.contentItem,"developerReviewNote").visible)
        click(findChild(review.contentItem,"developerUploadReviewed")); compare(Developers.uploads,1)
        compare(Developers.uploaded,shown,"what was read is what was sent")
        tryCompare(review,"visible",false)
        verify(findChild(logs.contentItem,"developerUploadedUrl").visible)
        click(findChild(logs.contentItem,"developerCopyUrl")); compare(Developers.urlCopied,1)
        compare(logs.autoTail,false)
        wait(1300); compare(Developers.logsRefreshed,1)
        logs.autoTail=true
        tryVerify(()=>Developers.logsRefreshed>=2,3000)
    }
    function test_copy_requires_a_reviewed_report_and_modal_blocks_background() {
        report.open(); tryCompare(report,"opened",true)
        compare(findChild(report.contentItem,"developerReviewedReport").text,Developers.review)
        compare(Developers.copied,0)
        verify(!findChild(report.contentItem,"developerUploadReviewed").visible)
        click(findChild(report.contentItem,"developerCopyReport"))
        compare(Developers.copied,1)
        verify(findChild(report.contentItem,"developerReportViewport").height>0)
        mouseClick(test,955,595)
        compare(backgroundClicks,0)
        tryCompare(report,"visible",false)
        compare(Developers.review,"")
    }
}
