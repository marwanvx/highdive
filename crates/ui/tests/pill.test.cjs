// Run with node --test crates/ui/tests/pill.test.cjs.
// The bar's own rules, run from Pill.qml and Drop.qml themselves, without a display.
const { readFileSync } = require("node:fs")
const { join } = require("node:path")
const assert = require("node:assert/strict")
const { test } = require("node:test")

// A Windows checkout has CRLF line ends.
const read = name => readFileSync(join(__dirname, "..", name), "utf8").replaceAll("\r\n", "\n")
const pill = read("Pill.qml"), drop = read("Drop.qml")

// A function of a QML file with `item`'s properties in reach.
function method(source, name, item) {
    const found = source.match(new RegExp("\n    function " + name + "\\((.*)\\) \\{\n([\\s\\S]*?)\n    \\}"))
        ?? source.match(new RegExp("\n    function " + name + "\\((.*)\\) \\{(.*)\\}\n"))
    assert.ok(found, name)
    const run = Function("item", ...found[1].split(", ").filter(Boolean), "with (item) {\n" + found[2] + "\n}")
    item[name] = (...args) => run(item, ...args)
}

// A one-line property's value for these properties.
function property(source, name, item) {
    const found = source.match(new RegExp("property \\w+ " + name + ": (.*)\n"))
    assert.ok(found, name)
    return Function("item", "with (item) { return " + found[1] + " }")(item)
}

test("the pill is as wide as its words, and a pointer on it holds its right end", () => {
    const item = { before: 40, after: 38, wordsWidth: 60, pin: -1, under: 0 }
    const edges = () => {
        item.rowWidth = property(pill, "rowWidth", item)
        item.rowRight = property(pill, "rowRight", item)
        return [property(pill, "wantL", item), property(pill, "wantR", item)]
    }
    assert.deepEqual(edges(), [-69, 69])
    item.wordsWidth = 200
    assert.deepEqual(edges(), [-139, 139])
    // Held: longer and shorter words grow to the left, and Stop at the right end does not move.
    item.pin = 69
    assert.deepEqual(edges(), [-209, 69])
    item.wordsWidth = 10
    assert.equal(edges()[1], 69)
    // The tools come centred under it.
    item.under = 128
    assert.deepEqual(edges(), [-64, 69])
})

test("what takes clicks covers the old shape and the new until it has slid there", () => {
    const item = { taken: [], need: [-30, 10, 30, 80, -80, 78, 80, 115], shrunk: 0 }
    item.shrink = { restart: () => item.shrunk++ }
    for (const name of ["cover", "same", "fit"]) method(pill, name, item)
    item.fit()
    assert.deepEqual(item.taken, item.need)
    assert.equal(item.shrunk, 0)
    item.need = [-30, 10, 30, 80, -40, 78, 40, 115]
    item.fit()
    assert.deepEqual(item.taken.slice(4), [-80, 78, 80, 115], "still as wide")
    assert.equal(item.shrunk, 1, "and given back later")
    // Only the drop: the pill's part is gone, not stretched to a corner.
    item.taken = item.need = [-30, 10, 30, 80, 0, 0, 0, 0]
    item.need = [-30, 10, 30, 80, -40, 78, 40, 115]
    item.fit()
    assert.deepEqual(item.taken.slice(4), [-40, 78, 40, 115])
})

test("nothing moves while the window is not on the screen", () => {
    const state = { onScreen: false, reduced: false, lasting: true, held: true, clock: 0, busyUntil: 9 }
    assert.equal(property(drop, "running", state), false)
    // Every timer and animation that could run by itself asks first.
    for (const source of [drop, pill]) {
        for (const found of source.matchAll(/\n +(?:Timer|FrameAnimation) \{[^}]*?running: (.*)\n/g))
            assert.match(found[1], /onScreen|drop\.running|pill\.menu/, found[1])
    }
})

test("the drop swings by how far the place it is held at moved", () => {
    const swung = []
    const live = { x: 0, y: 0 }
    let pointer
    const item = { dragged: false, x: 100, y: 0, core: 90, against: false, follow() {},
                   daemon: { pointer: () => pointer },
                   pill: { width: 200, carried: (dx, dy) => swung.push([dx, dy]), bump() {} },
                   Qt: { point: (x, y) => ({ x, y }) } }
    // As in QML: reading the property gives a view of it, which a later write changes.
    Object.defineProperty(item, "grip", { get: () => live, set: v => Object.assign(live, v) })
    method(read("Bar.qml"), "drag", item)
    // Taken hold of at (100, 90) of the window, then the pointer moves.
    pointer = { x: 210, y: 95 }
    item.drag(100, 90)
    pointer = { x: 170, y: 90 }
    item.drag(100, 90)
    assert.deepEqual(swung, [[10, 5], [-40, -5]])
})

function shaker() {
    let now = 0
    const item = { held: false, turned: 0, velocity: { x: 0, y: 0 }, movedAt: 0, clock: 0, landed: -1, dizzyUntil: 0, dizzy: false,
                   Date: { now: () => now }, Qt: { point: (x, y) => ({ x, y }) }, stir() {}, wake() {} }
    for (const name of ["carried", "putDown"]) method(drop, name, item)
    return (moves) => {
        for (const [dx, dy] of moves) { now += 16; item.carried(dx, dy) }
        item.putDown()
        return item.dizzyUntil > 0
    }
}

test("shaking makes it dizzy, a slow or straight carry does not", () => {
    const moves = f => Array.from({ length: 60 }, (_, i) => f(i))
    assert.equal(shaker()(moves(() => [3, 1])), false, "slow and straight")
    assert.equal(shaker()(moves(() => [30, 0])), false, "fast and straight")
    assert.equal(shaker()(moves(i => [4 * Math.cos(i / 3), 4 * Math.sin(i / 3)])), false, "a slow circle")
    assert.equal(shaker()(moves(i => [Math.floor(i / 6) % 2 ? -40 : 40, 2])), true, "shaken")
    assert.equal(shaker()(moves(i => [30 * Math.cos(i / 3), 30 * Math.sin(i / 3)])), true, "carried round fast")
})
