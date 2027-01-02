//! The device drivers of BatteryHub. They wait for answers and are not ours, so they belong into a process of their own.
use std::ffi::{c_char, CStr};
use std::time::Duration;

extern "C" {
    fn drivers_look(during_audio: bool, next: *mut u32) -> *const c_char;
    fn drivers_idle() -> u32;
    fn drivers_stop();
}

/// Whether one of the drivers has this maker and this device in it. Some know all devices of a maker, and do not say so here.
pub fn knows(vendor: u16, product: u16) -> bool {
    const NUMBERS: &[&[u16]] = include!(concat!(env!("OUT_DIR"), "/numbers.rs"));
    NUMBERS.iter().any(|n| n.binary_search(&vendor).is_ok() && n.binary_search(&product).is_ok())
}

/// The one who asks the devices. There must not be two of them, and it stays on its thread.
pub struct Drivers(std::marker::PhantomData<*const ()>);
impl Drivers {
    /// `None` when there is one already, or has been.
    pub fn start() -> Option<Self> {
        static TAKEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        (!TAKEN.swap(true, std::sync::atomic::Ordering::Relaxed)).then_some(Self(std::marker::PhantomData))
    }
    /// Ask all devices, which takes seconds. The answer is JSON on one line, and how long to wait until the next time. The G435 falls silent
    /// for a moment when it is asked, and is only asked while it plays nothing unless `during_audio` is set.
    pub fn look(&mut self, during_audio: bool) -> (String, Duration) {
        let mut next = 0;
        // It stays until the next call, which cannot come before this one is done.
        let text = unsafe { CStr::from_ptr(drivers_look(during_audio, &mut next)) }.to_string_lossy().into_owned();
        (text, Duration::from_millis(next.into()))
    }
    /// For how long nobody has touched anything, controllers included.
    pub fn idle(&mut self) -> Duration {
        Duration::from_millis(unsafe { drivers_idle() }.into())
    }
}
impl Drop for Drivers {
    fn drop(&mut self) {
        unsafe { drivers_stop() }
    }
}

#[cfg(test)]
mod tests {
    extern "C" {
        fn drivers_g435(mv: i32, charging: *mut bool) -> i32;
    }
    #[test]
    fn knows_its_own_devices() {
        // A Barracuda Pro of Razer, and two that only Battery Hub has.
        assert!(super::knows(0x1532, 0x053a));
        assert!(!super::knows(0x03f0, 0x01c6) && !super::knows(0x0414, 0x7a67));
    }
    /// For each voltage the level, and whether it is taken for charging. The first one is the first since the start.
    fn g435(all: &[i32]) -> Vec<(i32, bool)> {
        let one = |mv: i32| {
            let mut charging = false;
            (unsafe { drivers_g435(mv, &mut charging) }, charging)
        };
        one(0);
        all.iter().map(|mv| one(*mv)).collect()
    }
    #[test]
    fn knows_what_the_voltage_of_a_g435_means() {
        // Measured by g435-hub: one night without the charger, and a while on it.
        let night = g435(&[3750, 3735, 3720, 3705, 3702, 3699, 3690, 3672, 3624, 3555, 3450, 3318]);
        assert!(night.iter().all(|r| !r.1) && night.windows(2).all(|w| w[0].0 >= w[1].0), "{night:?}");
        assert_eq!((night[0].0, night[11].0), (41, 0));
        assert_eq!(g435(&[3810, 3912, 3939, 3945, 3978, 3999, 4005]).iter().map(|r| r.1).collect::<Vec<_>>(), [false, true, true, true, true, true, true]);
        // In small steps, and after it is taken off. A full one that was on its charger before the start is noticed too.
        assert_eq!(g435(&[3900, 3925, 3950, 3952, 3930, 3920]).iter().map(|r| r.1).collect::<Vec<_>>(), [false, false, true, true, false, false]);
        assert_eq!(g435(&[4182, 4182, 4190, 4165, 4163, 4140]).iter().map(|r| r.1).collect::<Vec<_>>(), [true, true, true, false, false, false]);
        assert_eq!(g435(&[4140, 4125]), [(94, false), (93, false)]);
    }
}
