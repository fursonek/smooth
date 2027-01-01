"""Request a temporary 1x + 2x configuration in the empty baseline session."""
import os
from gi.repository import Gio, GLib

assert os.environ['XDG_RUNTIME_DIR'].startswith(os.getcwd() + '/target/baseline.')
name = 'org.gnome.Mutter.DisplayConfig'
bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)


def call(method, args=None):
    return bus.call_sync(name, '/org/gnome/Mutter/DisplayConfig', name, method,
                         args, None, Gio.DBusCallFlags.NONE, 6000, None).unpack()


serial, physical, *_ = call('GetCurrentState')
logical = []
x = 0
for i, (spec, modes, _) in enumerate(physical):
    mode = next(m for m in modes if m[-1].get('is-current'))
    scale = 2 if mode[1] >= 2560 else 1
    logical.append((x, 0, scale, 0, i == 0, [(spec[0], mode[0], {})]))
    x += mode[1] // scale
assert {m[2] for m in logical} == {1, 2}
call('ApplyMonitorsConfig', GLib.Variant('(uua(iiduba(ssa{sv}))a{sv})', (serial, 1, logical, {})))
