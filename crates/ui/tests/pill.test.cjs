// Run with node --test crates/ui/tests/pill.test.cjs.
// The bar's rules for a slow computer and for its room, run from Pill.qml itself, without a display.
const { readFileSync } = require("node:fs")
const { join } = require("node:path")
const assert = require("node:assert/strict")
const { test } = require("node:test")

// A Windows checkout has CRLF line ends.
const source = readFileSync(join(__dirname, "..", "Pill.qml"), "utf8").replaceAll("\r\n", "\n")

// The functions of Pill.qml with this object as the item's properties.
function pill(state) {
    for (const name of ["paced", "retry", "settleBack"]) {
        const found = source.match(new RegExp("\n    function " + name + "\\((.*)\\) \\{\n([\\s\\S]*?)\n    \\}"))
        assert.ok(found, name)
        const run = Function("item", ...found[1].split(", ").filter(Boolean), "with (item) {\n" + found[2] + "\n}")
        state[name] = (...args) => run(state, ...args)
    }
    return state
}

const fresh = () => pill({ slow: false, pace: 0.016, struggle: 0, fine: 0, patience: 30000, retryAt: 0 })

// Frames of `dt` seconds for `seconds`; the time in milliseconds moves along.
function draw(bar, dt, seconds, from = 0) {
    for (let t = 0; t < seconds; t += dt) bar.paced(dt, from + t * 1000)
}

test("a moment of load does not take the light away", () => {
    const bar = fresh()
    draw(bar, 0.016, 5)
    draw(bar, 0.2, 1)
    assert.equal(bar.slow, false)
    draw(bar, 0.016, 5)
    assert.equal(bar.slow, false)
})

test("a gap is not a slow frame", () => {
    const bar = fresh()
    for (let i = 0; i < 100; i++) bar.paced(30, i)
    assert.equal(bar.slow, false)
    assert.equal(bar.pace, 0.016)
})

test("a computer that stays slow gets the plain bar, and tries again ever more rarely", () => {
    const bar = fresh()
    const waits = []
    let now = 0
    for (let i = 0; i < 7; i++) {
        draw(bar, 0.1, 10, now)
        assert.equal(bar.slow, true)
        const wait = bar.retryAt - now
        bar.retry(bar.retryAt - 1)
        assert.equal(bar.slow, true, "not before its time")
        now = bar.retryAt
        bar.retry(now)
        assert.equal(bar.slow, false)
        waits.push(Math.round(wait / 10000) * 10)
    }
    assert.deepEqual(waits, [30, 60, 120, 240, 480, 600, 600])
})

test("after a while without trouble the next one is short again", () => {
    const bar = fresh()
    draw(bar, 0.1, 10)
    bar.retry(bar.retryAt)
    draw(bar, 0.016, 12)
    assert.equal(bar.slow, false)
    assert.equal(bar.patience, 30000)
})

test("the body lets go of unused room only for a clear gain", () => {
    const bar = pill({ floor: 400, recent: 390, needs: 200 })
    bar.settleBack()
    assert.equal(bar.floor, 400)
    assert.equal(bar.recent, 200)
    bar.settleBack()
    assert.equal(bar.floor, 200)
})
