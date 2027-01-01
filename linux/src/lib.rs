//! Tiny GI ABI. Frame callbacks never wait on a socket or a daemon. There is
//! no allocator or callback across this boundary.
use smooth_motion::Spring;

/// Sample a spring, with exactly the same terminal condition as Animated::at.
///
/// # Safety
/// The GI caller supplies two writable, distinct float out-parameters.
#[no_mangle]
pub unsafe extern "C" fn smooth_sample(omega: f32, zeta: f32, from: f32, velocity: f32, target: f32, elapsed: f32, x: *mut f32, v: *mut f32) {
    let s = Spring::new(omega, zeta);
    let (a, b) = if omega <= 0. || elapsed > s.settle(0.0005) { (target, 0.) } else { s.sample(from, velocity, target, elapsed) };
    unsafe {
        *x = a;
        *v = b;
    }
}
