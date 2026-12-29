//! Native Android NDK gyroscope and accelerometer reader for Tilt / Gyro steering.
//!
//! Zero Java/Kotlin logic: calls `ASensorManager_*` directly through `ndk-sys`
//! on a dedicated sensor thread with isolated `unsafe`.

#[cfg(target_os = "android")]
pub fn spawn_imu_loop(
    on_sample: impl Fn(controller_input::ImuSample) + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    use std::time::{Duration, Instant};

    std::thread::Builder::new()
        .name("smooth-ctrl-imu".into())
        .spawn(move || unsafe {
            let looper = ndk_sys::ALooper_prepare(ndk_sys::ALOOPER_PREPARE_ALLOW_NON_CALLBACKS as _);
            if looper.is_null() {
                return;
            }
            let manager = ndk_sys::ASensorManager_getInstance();
            if manager.is_null() {
                return;
            }
            let queue = ndk_sys::ASensorManager_createEventQueue(
                manager,
                looper,
                1,
                None,
                std::ptr::null_mut(),
            );
            if queue.is_null() {
                return;
            }

            let accel = ndk_sys::ASensorManager_getDefaultSensor(
                manager,
                ndk_sys::ASENSOR_TYPE_ACCELEROMETER as _,
            );
            let gyro = ndk_sys::ASensorManager_getDefaultSensor(
                manager,
                ndk_sys::ASENSOR_TYPE_GYROSCOPE as _,
            );
            if !accel.is_null() {
                ndk_sys::ASensorEventQueue_enableSensor(queue, accel);
                ndk_sys::ASensorEventQueue_setEventRate(queue, accel, 16_000);
            }
            if !gyro.is_null() {
                ndk_sys::ASensorEventQueue_enableSensor(queue, gyro);
                ndk_sys::ASensorEventQueue_setEventRate(queue, gyro, 16_000);
            }

            let mut last = Instant::now();
            let mut ax = 0.0f32;
            let mut ay = 0.0f32;
            let mut az = 9.81f32;
            let mut gx = 0.0f32;
            let mut gy = 0.0f32;
            let mut gz = 0.0f32;
            let mut buf: [ndk_sys::ASensorEvent; 8] = std::mem::zeroed();

            loop {
                ndk_sys::ALooper_pollOnce(
                    20,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                let count = ndk_sys::ASensorEventQueue_getEvents(queue, buf.as_mut_ptr(), buf.len());
                if count <= 0 {
                    std::thread::sleep(Duration::from_millis(4));
                    continue;
                }
                let mut updated = false;
                for ev in &buf[..(count as usize).min(buf.len())] {
                    let v = ev.__bindgen_anon_1.__bindgen_anon_1.vector;
                    if ev.type_ == ndk_sys::ASENSOR_TYPE_ACCELEROMETER as i32 {
                        ax = v.__bindgen_anon_1.__bindgen_anon_1.x;
                        ay = v.__bindgen_anon_1.__bindgen_anon_1.y;
                        az = v.__bindgen_anon_1.__bindgen_anon_1.z;
                        updated = true;
                    } else if ev.type_ == ndk_sys::ASENSOR_TYPE_GYROSCOPE as i32 {
                        gx = v.__bindgen_anon_1.__bindgen_anon_1.x;
                        gy = v.__bindgen_anon_1.__bindgen_anon_1.y;
                        gz = v.__bindgen_anon_1.__bindgen_anon_1.z;
                        updated = true;
                    }
                }
                if updated {
                    let now = Instant::now();
                    let dt = now.duration_since(last).as_secs_f32().clamp(0.001, 0.1);
                    last = now;
                    on_sample(controller_input::ImuSample {
                        accel_x: ax,
                        accel_y: ay,
                        accel_z: az,
                        gyro_x: gx,
                        gyro_y: gy,
                        gyro_z: gz,
                        dt_secs: dt,
                    });
                }
            }
        })
        .ok()
}

#[cfg(not(target_os = "android"))]
pub fn spawn_imu_loop(
    _on_sample: impl Fn(controller_input::ImuSample) + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    None
}
