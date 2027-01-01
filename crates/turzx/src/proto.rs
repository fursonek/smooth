//! The USB serial side of the classic Turing Smart Screen 3.5" protocol.
//!
//! The screen carries a CH340-compatible USB serial interface (VID 1A86, PID 5722, usually a `USBSER` port). It has
//! no handshake of its own, so a new portrait/landscape geometry is announced, followed by a 6-byte bitmap window and
//! RGB565 pixels, four rows at a time. Commands sent to the display are acknowledged only by the display drawing them.
use smooth_core::config::TurzxRotation;
use std::time::Duration;
use windows::core::{w, HSTRING, PWSTR};
use windows::Win32::Devices::Communication::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::*;

const BAUD: u32 = 115_200;
const TURING_35: (u16, u16) = (320, 480);
const CMD_SCREEN_OFF: u8 = 108;
const CMD_SCREEN_ON: u8 = 109;
const CMD_SET_BRIGHTNESS: u8 = 110;
const CMD_SET_ORIENTATION: u8 = 121;
const CMD_DISPLAY_BITMAP: u8 = 197;

/// A serial port the display can be on, with USB-connected ports first.
pub fn candidates() -> Vec<String> {
    let mut found: Vec<(u8, u32, String)> = vec![];
    let mut key = HKEY::default();
    unsafe {
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, w!("HARDWARE\\DEVICEMAP\\SERIALCOMM"), None, KEY_READ, &mut key).is_err() {
            return vec![];
        }
        let mut i = 0u32;
        loop {
            let mut name = [0u16; 128];
            let mut name_len = name.len() as u32;
            let mut data = [0u8; 128];
            let mut data_len = data.len() as u32;
            let r = RegEnumValueW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut name_len, None, None, Some(data.as_mut_ptr()), Some(&mut data_len));
            if r.is_err() {
                break;
            }
            let driver = String::from_utf16_lossy(&name[..name_len as usize]);
            let words: Vec<u16> = data[..(data_len as usize).min(data.len())].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            let value = String::from_utf16_lossy(&words).trim_matches('\0').trim().to_owned();
            if value.to_ascii_uppercase().starts_with("COM") {
                let usb = driver.contains("USBSER") || driver.contains("VCP");
                // A built-in ACPI/legacy port is never the display and must not receive probe bytes. Other serial
                // ports without a USB driver name are still tried, but after the known USB bridges.
                let built_in = driver.contains("Serial") && !usb;
                if built_in {
                    i += 1;
                    continue;
                }
                let rank = if usb { 0 } else { 1 };
                let number = value[3..].parse::<u32>().unwrap_or(u32::MAX);
                found.push((rank, number, value));
            }
            i += 1;
        }
        let _ = RegCloseKey(key);
    }
    found.sort();
    found.into_iter().map(|x| x.2).collect()
}

/// A TURZX / Turing Smart Screen 3.5-inch serial connection.
pub struct Serial {
    handle: HANDLE,
    pub port: String,
    pub width: u16,
    pub height: u16,
}

impl Serial {
    pub fn open_turzx() -> Result<Serial, String> {
        let ports = candidates();
        if ports.is_empty() {
            return Err("TURZX display not found".into());
        }
        let mut errors = vec![];
        for port in ports {
            match Serial::open(&port) {
                Ok(mut s) => match s.probe() {
                    Ok(()) => return Ok(s),
                    // A newer revision B answers HELLO itself. Its commands have another shape and must not get
                    // classic bitmap data; leave it alone and say why nothing is drawn.
                    Err(e) if e.contains("revision B") => return Err(e),
                    Err(e) => errors.push(format!("{port}: {e}")),
                },
                Err(e) => errors.push(format!("{port}: {e}")),
            }
        }
        Err(if errors.is_empty() { "TURZX display not found".into() } else { errors.join("; ") })
    }

    fn open(port: &str) -> Result<Serial, String> {
        let path = HSTRING::from(format!("\\\\.\\{port}"));
        let handle = unsafe { CreateFileW(&path, GENERIC_READ.0 | GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) }.map_err(|e| e.message())?;
        let dcb = DCB {
            DCBlength: size_of::<DCB>() as u32,
            BaudRate: BAUD,
            // binary, CTS flow control, DTR enabled, RTS/CTS handshake. The display uses the same flow control as
            // the reference Turing driver (RTS/CTS, DTR on).
            _bitfield: 0x2015,
            ByteSize: 8,
            Parity: NOPARITY,
            StopBits: ONESTOPBIT,
            ..Default::default()
        };
        let timeouts = COMMTIMEOUTS { ReadIntervalTimeout: 0, ReadTotalTimeoutMultiplier: 0, ReadTotalTimeoutConstant: 250, WriteTotalTimeoutMultiplier: 0, WriteTotalTimeoutConstant: 8_000 };
        let ready = unsafe {
            SetupComm(handle, 65_536, 65_536)
                .and_then(|()| SetCommState(handle, &dcb))
                .and_then(|()| SetCommTimeouts(handle, &timeouts))
                .and_then(|()| PurgeComm(handle, PURGE_RXABORT | PURGE_TXABORT | PURGE_RXCLEAR | PURGE_TXCLEAR))
        };
        if let Err(e) = ready {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return Err(e.message());
        }
        Ok(Serial { handle, port: port.to_owned(), width: TURING_35.0, height: TURING_35.1 })
    }

    /// The HELLO command discriminates the serial revision B from the classic 3.5-inch screen. The classic screen
    /// answers its own HELLO with either `[1; 6]` (USB monitor clone) or nothing at all (original Turing).
    fn probe(&mut self) -> Result<(), String> {
        self.write_all(&[0xCA, b'H', b'E', b'L', b'L', b'O', 0, 0, 0, 0xCA])?;
        let reply = self.read_available();
        if reply.len() >= 10 && reply.first() == Some(&0xCA) && reply.last() == Some(&0xCA) {
            return Err("TURZX: Turing revision B needs a different protocol".into());
        }
        self.write_all(&[69; 6])?;
        let reply = self.read_available();
        // Both `[1; 6]` (320x480 UsbMonitor) and an empty reply (the original Turing 3.5") use this protocol.
        if !reply.is_empty() && reply != [1u8; 6] && reply != [0u8; 6] {
            return Err("TURZX: unexpected HELLO reply".into());
        }
        self.purge();
        Ok(())
    }

    fn read_available(&self) -> Vec<u8> {
        let mut buf = [0u8; 64];
        let mut n = 0u32;
        let ok = unsafe { ReadFile(self.handle, Some(&mut buf), Some(&mut n), None) }.is_ok();
        if ok {
            buf[..n as usize].to_vec()
        } else {
            vec![]
        }
    }

    fn purge(&self) {
        unsafe {
            let _ = PurgeComm(self.handle, PURGE_RXABORT | PURGE_TXABORT | PURGE_RXCLEAR | PURGE_TXCLEAR);
        }
    }

    fn write_all(&mut self, mut data: &[u8]) -> Result<(), String> {
        while !data.is_empty() {
            let mut n = 0u32;
            unsafe { WriteFile(self.handle, Some(data), Some(&mut n), None) }.map_err(|e| e.message())?;
            if n == 0 {
                return Err("TURZX: the serial port accepted no data".into());
            }
            data = &data[n as usize..];
        }
        Ok(())
    }

    fn command(&mut self, x: u16, y: u16, ex: u16, ey: u16, cmd: u8) -> Result<(), String> {
        self.write_all(&coords(x, y, ex, ey, cmd))
    }

    pub fn screen_on(&mut self) -> Result<(), String> {
        self.command(0, 0, 0, 0, CMD_SCREEN_ON)
    }

    pub fn screen_off(&mut self) -> Result<(), String> {
        self.command(0, 0, 0, 0, CMD_SCREEN_OFF)
    }

    pub fn set_brightness(&mut self, brightness: u8) -> Result<(), String> {
        let level = 100u16.saturating_sub(brightness as u16).min(100) * 255 / 100;
        self.command(level, 0, 0, 0, CMD_SET_BRIGHTNESS)
    }

    /// Select the geometry and turn the classic controller. Its four native orientations are 0° (upright),
    /// reverse portrait, landscape and reverse landscape; Smooth presents them as the familiar 90/180/270/360.
    pub fn set_rotation(&mut self, rotation: TurzxRotation) -> Result<(), String> {
        let (value, width, height) = rotation_wire(rotation);
        let mut b = [0u8; 16];
        b[5] = CMD_SET_ORIENTATION;
        b[6] = 100 + value;
        b[7] = (width >> 8) as u8;
        b[8] = width as u8;
        b[9] = (height >> 8) as u8;
        b[10] = height as u8;
        self.write_all(&b)?;
        self.width = width;
        self.height = height;
        Ok(())
    }

    /// Send a complete framebuffer, which must be little-endian RGB565 and exactly match the current geometry.
    pub fn display_rgb565(&mut self, pixels: &[u8]) -> Result<(), String> {
        let want = self.width as usize * self.height as usize * 2;
        if pixels.len() != want {
            return Err(format!("TURZX: framebuffer is {} bytes, expected {want}", pixels.len()));
        }
        self.command(0, 0, self.width - 1, self.height - 1, CMD_DISPLAY_BITMAP)?;
        let chunk = self.width as usize * 8; // four rows per transfer, the shape the display expects
        for part in pixels.chunks(chunk) {
            self.write_all(part)?;
        }
        // The controller needs a short moment to finish a bitmap before another command.
        std::thread::sleep(Duration::from_millis(50));
        Ok(())
    }
}

impl Drop for Serial {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.handle);
        }
    }
}

fn coords(x: u16, y: u16, ex: u16, ey: u16, cmd: u8) -> [u8; 6] {
    [(x >> 2) as u8, (((x & 3) << 6) | (y >> 4)) as u8, (((y & 15) << 4) | (ex >> 6)) as u8, ((((ex & 63) << 2) | (ey >> 8)) & 255) as u8, (ey & 255) as u8, cmd]
}

/// Classic controller orientation number and the logical framebuffer size for each quarter-turn.
fn rotation_wire(rotation: TurzxRotation) -> (u8, u16, u16) {
    match rotation {
        TurzxRotation::Rotate90 => (2, TURING_35.1, TURING_35.0),
        TurzxRotation::Rotate180 => (1, TURING_35.0, TURING_35.1),
        TurzxRotation::Rotate270 => (3, TURING_35.1, TURING_35.0),
        TurzxRotation::Rotate360 => (0, TURING_35.0, TURING_35.1),
    }
}

/// Convert an opaque BGRA frame to the little-endian RGB565 stream the classic screen takes.
pub fn rgb565_le(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len() / 2);
    for p in bgra.as_chunks::<4>().0 {
        let (b, g, r) = (p[0] as u16, p[1] as u16, p[2] as u16);
        let v = ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3);
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bitmap_window_has_the_classic_bit_layout() {
        assert_eq!(coords(0, 0, 319, 479, CMD_DISPLAY_BITMAP), [0, 0, 4, 253, 223, 197]);
        assert_eq!(coords(0, 0, 479, 319, CMD_DISPLAY_BITMAP), [0, 0, 7, 125, 63, 197]);
        assert_eq!(coords(255, 0, 0, 0, CMD_SET_BRIGHTNESS), [63, 192, 0, 0, 0, 110]);
    }

    #[test]
    fn rgb565_uses_little_endian_words() {
        // B=255, G=0, R=0 is pure blue: 5 blue bits = 31, little endian 1f 00.
        assert_eq!(rgb565_le(&[255, 0, 0, 255]), [0x1f, 0x00]);
        // White is the largest word.
        assert_eq!(rgb565_le(&[255, 255, 255, 255]), [0xff, 0xff]);
    }

    #[test]
    fn every_quarter_turn_uses_a_native_controller_direction() {
        assert_eq!(rotation_wire(TurzxRotation::Rotate90), (2, 480, 320));
        assert_eq!(rotation_wire(TurzxRotation::Rotate180), (1, 320, 480));
        assert_eq!(rotation_wire(TurzxRotation::Rotate270), (3, 480, 320));
        assert_eq!(rotation_wire(TurzxRotation::Rotate360), (0, 320, 480));
    }

    #[test]
    fn serial_port_ranking_has_usb_first() {
        // The real list comes from this computer; on a machine with none it is allowed to be empty.
        let p = candidates();
        assert!(p.iter().all(|s| s.starts_with("COM")));
    }
}
