import QtQuick
import "qrc:/qt/qml/app/chilpa/kit/qml/Theme"
import "qrc:/qt/qml/app/chilpa/kit/qml/Components"
import "../Components"
import "../Patterns"

// What the details of a record are made of.
Item {
    id: gallery
    implicitWidth: Metrics.settingsMaxWidth
    implicitHeight: samples.implicitHeight + Metrics.contentHorizontalMargins

    Column {
        id: samples
        x: Metrics.contentX; y: Metrics.contentX
        width: gallery.width - Metrics.contentHorizontalMargins
        spacing: Metrics.gap12
        SectionHeader { width: parent.width; title: "The people of a record, in one line" }
        PeopleLine {
            width: Metrics.rightPanel
            people: ({ artist_html: "<a href=\"0\">Example Conductor</a> (Conductor) \u00b7 <a href=\"1\">The Example Players</a> (Orchestra)",
                artist_links: [{ name: "Example Conductor", role: "Conductor" }, { name: "The Example Players", role: "Orchestra" }] })
        }
        SectionHeader { width: parent.width; title: "The panel" }
        PersonRow { width: Metrics.rightPanel; activeImages: false; person: ({ name: "Example Conductor", roles: "Conductor, Soloist", target: "artist", key: "Example Conductor" }) }
        PersonRow { width: Metrics.rightPanel; activeImages: false; person: ({ name: "Someone without a page", roles: "Choir" }) }
        PanelSection { text: "A section" }
        DetailsButton {}
        RecordAddresses { width: Metrics.rightPanel; label: ({ name: "Example Records", target: "" }); sites: [{ name: "MusicBrainz" }, { name: "Discogs" }, { name: "Last.fm" }] }
        FoldedPanel { width: Metrics.rightPanel; title: "Folded to its title" }
        // With nothing to show, and the plan its card would follow.
        DetailsPanel { width: Metrics.rightPanel; height: plan.at.details.height; PanelPlan { id: plan; details: true; height: Metrics.detailsMin } }
    }
}
