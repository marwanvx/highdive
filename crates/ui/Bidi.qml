import QtQuick

// Which way a text runs, as Unicode's bidirectional algorithm decides it: a paragraph by its first strong
// character. The engine orders the letters inside one Text; this is for words laid out one by one.
QtObject {
    // "L", "R", or "" when the text has only digits, punctuation or emoji.
    function direction(text) {
        const rtl = "\u200f\u05be\u05c0\u05c3\u05c6\u05d0-\u05ff\u0608\u060b\u060d\u061b-\u064a\u066d-\u066f\u0671-\u06d5\u06e5\u06e6\u06ee\u06ef\u06fa-\u07b1\u07c0-\u07ea\u0800-\u085f\u0860-\u08c9\ufb1d\ufb1f-\ufb28\ufb2a-\ufd3d\ufd50-\ufdfc\ufe70-\ufefc"
        const ltr = "A-Za-z\u00c0-\u00d6\u00d8-\u00f6\u00f8-\u02b8\u0370-\u0373\u0376-\u0377\u037b-\u037d\u0386\u0388-\u0482\u048a-\u0589\u0900-\u1fff\u2c00-\u2dff\u3040-\u30ff\u3400-\u9fff\ua000-\ud7ff\uf900-\ufaff\uff21-\uff3a\uff41-\uff5a\uff66-\uffdc"
        const first = text.match(new RegExp("[" + rtl + ltr + "]"))
        return !first ? "" : new RegExp("[" + rtl + "]").test(first[0]) ? "R" : "L"
    }

    // Each line of `all`: whether it runs right to left, and its words in the order they are read. Words of the
    // other direction stay together, so that the text engine orders them; scripts without spaces break between
    // letters. `from` counts the words of the lines above, and one for each line break.
    function paragraphs(all) {
        let from = 0
        return all.split("\n").map(line => {
            const words = line.split(/\s+/).filter(w => w !== "")
            const rtl = direction(line) === "R", against = rtl ? "L" : "R"
            const out = []
            let run = ""
            // The mark gives the run the paragraph's direction, so that its last full stop lands on the right side.
            const close = () => { if (run) out.push((rtl ? "\u200f" : "\u200e") + run); run = "" }
            words.forEach((word, i) => {
                const own = direction(word)
                // Digits and signs inside such a run belong to it; in right-to-left text, digits after it too.
                if (own === against || own === "" && run !== "" && (rtl && /^[0-9]/.test(word) || direction(words.slice(i + 1).join(" ")) === against)) {
                    run += (run ? " " : "") + word
                    return
                }
                close()
                const parts = word.match(/[\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff][\u3001\u3002\uff01\uff0c\uff1f]*|[^\u3040-\u30ff\u3400-\u9fff\uf900-\ufaff]+/g) || [word]
                for (let k = 0; k < parts.length; k++) out.push(parts[k] + (k < parts.length - 1 ? "\u2060" : ""))
            })
            close()
            const paragraph = { rtl: rtl, from: from, words: out }
            from += out.length + 1
            return paragraph
        })
    }
}
