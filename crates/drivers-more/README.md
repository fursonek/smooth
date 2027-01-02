# The drivers of Battery Hub

`vendor` holds the device code of [Battery Hub](https://github.com/battery-hub/battery-hub), MIT, © 2026 Battery Hub contributors, as it is in
version 3.0.0, commit `eaa1f7a1f3e1f09a00f7214f43dfcfc5453ced96`. It is from `rust/hub-core/src`. Nothing in there is changed, and its licence is in
`vendor/LICENSE`. `vendor/types.rs` is the end of its `lib.rs`. This is not the BatteryHub of `crates/drivers`; only the names are alike.

Left out is everything that is not about asking a device: windows, settings, reports, and all that uses the internet.

`src` is ours. It asks only devices that the drivers in `crates/drivers` do not know. Some of the drivers are never used: those for devices that
the others read by protocol (most of Logitech, Sony and Nintendo), and those that would have to listen all the time.

Many of the devices in its lists are marked there as unconfirmed: their numbers are known, but nobody has tried them yet.
