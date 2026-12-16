"""Run from the repo root after cargo build in a GTK 4 Wayland session."""
import os

if os.environ.get("HIGHDIVE_LIVE_PORTAL") != "1":
    raise SystemExit(0)

import subprocess

import gi

gi.require_version("Gtk", "4.0")
from gi.repository import GLib, Gtk

Gtk.init()
loop = GLib.MainLoop()
window = Gtk.Window(title="Highdive scroll test")
page = Gtk.ScrolledWindow()
page.set_child(Gtk.Label(label="\n".join(map(str, range(500)))))
window.set_child(page)
deltas = []


def record(_, dx, dy):
    print("scroll", dx, dy, flush=True)
    deltas.append(dy)
    return False


def run(*_):
    motion.disconnect(handler)
    result = subprocess.run(["target/debug/highdive", "debug", "scroll", "down"], timeout=5)
    if result.returncode:
        loop.quit()
    else:
        GLib.timeout_add(700, loop.quit)


motion = Gtk.EventControllerMotion.new()
handler = motion.connect("enter", run)
window.add_controller(motion)
scroll = Gtk.EventControllerScroll.new(Gtk.EventControllerScrollFlags.BOTH_AXES)
scroll.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
scroll.connect("scroll", record)
window.add_controller(scroll)
window.connect("close-request", lambda *_: loop.quit())
window.fullscreen()
window.present()
GLib.timeout_add_seconds(8, loop.quit)
loop.run()
position = page.get_vadjustment().get_value()
print("page offset", position)
raise SystemExit(0 if sum(deltas) > 0 and position > 0 else 1)
