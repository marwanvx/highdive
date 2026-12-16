# A GTK3 window for the live test: an entry and a button that logs the entry's text when pressed.
import sys
import gi

gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GdkX11", "3.0")
from gi.repository import GLib, Gdk, Gtk, GdkX11  # noqa: F401

log = sys.argv[1]
# Big, theme-independent changes, so the agent's frame comparison sees every click.
css = Gtk.CssProvider()
css.load_from_data(b"entry { background-image: none; background-color: #ffffff; } entry:focus { background-color: #ff9999; } button { background-image: none; }")
Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_USER)
win = Gtk.Window(title="highdive-test")
win.set_default_size(320, 200)
win.move(40, 30)
fixed = Gtk.Fixed()
win.add(fixed)
entry = Gtk.Entry()
entry.set_size_request(240, 30)
fixed.put(entry, 20, 20)
button = Gtk.Button(label="Greet")
button.set_size_request(120, 40)
fixed.put(button, 20, 80)


def pressed(_):
    with open(log, "a") as f:
        f.write("clicked " + entry.get_text() + "\n")
    button.set_label("Greeted " + entry.get_text())


button.connect("clicked", pressed)
status = Gtk.Label(label="")
fixed.put(status, 20, 140)
# A click on the entry must change the picture, whatever has the focus already.
entry.connect("button-press-event", lambda *a: status.set_markup("<big><b>entry clicked</b></big>") or False)
win.connect("destroy", Gtk.main_quit)
win.show_all()
win.present()
# Tell the test the window is mapped and drawn, and which X window it is (there is no window manager to focus it).
GLib.timeout_add(500, lambda: open(log + ".ready", "w").write(str(win.get_window().get_xid())))
Gtk.main()
