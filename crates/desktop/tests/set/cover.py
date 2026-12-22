# Throwaway window for tests/set.rs: a button, a field and a spin box, then something on top of them.
# usage: cover.py gtk3|gtk4 base|overlay|popover|dialog|disabled
import sys

import gi

TOOLKIT, SCENE = sys.argv[1], sys.argv[2]
NEW = TOOLKIT == "gtk4"
gi.require_version("Gtk", "4.0" if NEW else "3.0")
if NEW:
    gi.require_version("Adw", "1")
    from gi.repository import Adw
from gi.repository import GLib, Gtk


def say(*what):
    print(*what, flush=True)


def later(run):
    GLib.timeout_add(500, lambda: run() and False)


def build(window):
    overlay = Gtk.Overlay()
    box = Gtk.Box(orientation=1)
    button = Gtk.Button(label="Under")
    name = Gtk.Entry()
    count = Gtk.SpinButton.new_with_range(1, 10, 1)
    for widget, label in ((button, "Under"), (name, "Name"), (count, "Count")):
        if NEW:
            widget.update_property([Gtk.AccessibleProperty.LABEL], [label])
            box.append(widget)
        else:
            widget.get_accessible().set_name(label)
            box.pack_start(widget, False, False, 2)
    button.connect("clicked", lambda *_: say("Under clicked"))
    name.connect("changed", lambda *_: say("Name", name.get_text()))
    count.connect("value-changed", lambda *_: say("Count", int(count.get_value())))
    front = Gtk.Button(label="Front")
    if NEW:
        overlay.set_child(box)
        window.set_content(overlay)
    else:
        overlay.add(box)
        window.add(overlay)
    if SCENE == "overlay":
        cover = Gtk.Box(orientation=1) if NEW else Gtk.EventBox()
        if NEW:
            cover.add_css_class("background")
            front.set_vexpand(True)
            cover.append(front)
        else:
            cover.add(front)
        overlay.add_overlay(cover)
    elif SCENE == "popover":
        popover = Gtk.Popover.new(button)
        inside = Gtk.Box(orientation=1)
        front.set_size_request(400, 400)
        inside.add(front)
        popover.add(inside)
        later(lambda: (popover.show_all(), popover.popup()))
    elif SCENE == "dialog":
        dialog = Adw.Dialog(title="Modal", content_width=480, content_height=580)
        dialog.set_child(front)
        later(lambda: dialog.present(window))
    elif SCENE == "disabled":
        box.set_sensitive(False)


def start(app=None):
    if NEW:
        window = Adw.ApplicationWindow(application=app, title="cover")
    else:
        window = Gtk.Window(title="cover")
        window.connect("destroy", Gtk.main_quit)
    window.set_default_size(500, 600)
    build(window)
    window.present() if NEW else window.show_all()


if NEW:
    application = Adw.Application()
    application.connect("activate", start)
    application.run([])
else:
    start()
    Gtk.main()
