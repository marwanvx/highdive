"""Throwaway window for tests/set.rs: every change the app itself sees is printed."""

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gtk  # noqa: E402


def say(*what):
    print(*what, flush=True)


def named(widget, name):
    widget.get_accessible().set_name(name)
    box.pack_start(widget, False, False, 2)
    return widget


window = Gtk.Window(title="set-gtk3")
window.set_default_size(500, 600)
box = Gtk.Box(orientation=1)
window.add(box)

name = named(Gtk.Entry(), "Name")
name.set_text("old")
name.connect("changed", lambda e: say("Name", e.get_text()))
readonly = named(Gtk.Entry(), "Readonly")
readonly.set_text("fixed")
readonly.set_editable(False)
secret = named(Gtk.Entry(), "Secret")
secret.set_visibility(False)
secret.connect("changed", lambda e: say("Secret written"))

for label, widget in (
    ("Volume", Gtk.Scale.new_with_range(0, 0, 100, 1)),
    ("Count", Gtk.SpinButton.new_with_range(1, 10, 1)),
):
    named(widget, label).connect("value-changed", lambda w, k=label: say(k, int(w.get_value())))

combo = Gtk.ComboBoxText()
for text in ("Red", "Green", "Blue"):
    combo.append_text(text)
combo.set_active(0)
combo.connect("changed", lambda c: say("Color", c.get_active_text()))
named(combo, "Color")

tabs = Gtk.Notebook()
for text in ("First", "Second"):
    tabs.append_page(Gtk.Label(label=text + " body"), Gtk.Label(label=text))
tabs.connect("switch-page", lambda _n, _p, index: say("Tab", index))
named(tabs, "Tabs")

scroller = Gtk.ScrolledWindow()
scroller.set_size_request(400, 120)
rows = Gtk.ListBox()
for i in range(60):
    rows.add(Gtk.Button(label=f"item {i}"))
rows.connect("row-selected", lambda _l, row: row and say("Row", row.get_index()))
scroller.add(rows)
named(scroller, "Scroller")

window.connect("destroy", Gtk.main_quit)
window.show_all()
Gtk.main()
