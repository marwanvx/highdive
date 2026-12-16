"""Child of the ignored gtk_delivery test. Acknowledge only observed events."""
import gi

gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, GLib, Gtk

Gtk.init()
loop = GLib.MainLoop()
window = Gtk.Window(title="Highdive EIS event test")
stage = 0


def advance(expected):
    global stage
    if stage == expected and window.is_active() and window.is_fullscreen():
        stage += 1
        print(stage, flush=True)


def ready():
    advance(0)
    return stage == 0


def on_target(x, y):
    return abs(x - 307) <= 3 and abs(y - 223) <= 3


def motion(_, x, y):
    if on_target(x, y):
        advance(1)


def click(_, count, x, y):
    if count == 1 and on_target(x, y):
        advance(2)


def wheel(_, dx, dy):
    if dx == 0 and dy > 0:
        advance(3)
    return True


def key(_, symbol, code, state):
    if symbol == Gdk.KEY_F8:
        advance(4)
    return True


for controller, signal, callback in [
    (Gtk.EventControllerMotion.new(), "motion", motion),
    (Gtk.GestureClick.new(), "released", click),
    (Gtk.EventControllerScroll.new(Gtk.EventControllerScrollFlags.BOTH_AXES), "scroll", wheel),
    (Gtk.EventControllerKey.new(), "key-pressed", key),
]:
    if signal == "motion":
        controller.connect("enter", motion)
    controller.connect(signal, callback)
    window.add_controller(controller)

window.connect("close-request", lambda *_: loop.quit())
window.fullscreen()
window.present()
GLib.timeout_add(850, ready)
GLib.timeout_add_seconds(8, loop.quit)
loop.run()
