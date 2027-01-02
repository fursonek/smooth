# The drivers of BatteryHub

`vendor` holds the device drivers of [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor) by krisgfx9 and its
contributors, GPL-3.0-or-later, as they are in commit `c46ba83205b33097d26b7e22fb43f7fad679c5ec` (2026-12-24). Nothing in there is changed.
What they are based on themselves is named at the top of each file and in `vendor/THIRD_PARTY_NOTICES.txt`. HeadsetControl, which is named
there too, is not included.

`src/bridge.cpp` is ours. It has the three functions that the drivers expect from the rest of BatteryHub, and decides in the same way as its
`main.cpp` how long a level counts.

To bring them up to date, copy `src/drivers/*`, `src/devices.cpp`, `src/hid.cpp` and the headers they include over the old ones, and write the new
commit down here.

The level of a G435 comes from its voltage. The bridge turns that into a percentage with the table of
[g435-hub](https://github.com/minchiki/g435-hub) (MIT, © 2026 G435 Hub contributors), whose lower half was measured on a real headset. While it is
on its charger the voltage, and so the percentage, is too high.
