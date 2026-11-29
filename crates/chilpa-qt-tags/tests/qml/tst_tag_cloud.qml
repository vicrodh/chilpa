import QtQuick
import QtTest
import app.chilpa.tags
import "../../qml/Patterns"

// A cloud that is born with its words, as the Tags screen opens on a
// library that already has tags, measures every word before it is laid out:
// a word with no width is placed on top of the others.
TestCase {
    name: "TagCloud"
    when: windowShown
    visible: true
    width: 900
    height: 400

    TagCloud {
        id: born
        width: 800
        height: 300
        tags: [{ id: 11, label: "Pop Hit", name: "Pop Hit", group: "mine", value: 4, picked: false },
               { id: 12, label: "Anime", name: "Anime", group: "mine", value: 4, picked: false }]
    }

    function test_a_cloud_born_with_words_lays_them_out_measured() {
        tryVerify(() => Tags.lastPack.length === 2, 1000, "it was laid out")
        // Measured at 100 px a letter is a third of that or more; at the
        // default size it is a tenth.
        const labels = { 11: "Pop Hit", 12: "Anime" }
        for (const word of Tags.lastPack) {
            verify(word.unit > 0.3 * labels[word.id].length, "word " + word.id + " measured at its size: " + JSON.stringify(word))
            verify(word.bold > word.unit, "word " + word.id + " measured bold: " + JSON.stringify(word))
        }
    }
}
