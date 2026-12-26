// Shared by the catalogue builder and tr. Sample three bytes and the length,
// then mix them into one byte. A full string comparison resolves collisions.
fn bucket(key: &str) -> usize {
    let s = key.as_bytes();
    let n = s.len();
    if n == 0 {
        return 0;
    }
    let sample = u32::from_le_bytes([s[0], s[n / 2], s[n - 1], n as u8]);
    (sample.wrapping_mul(0x9e37_79b9) >> 24) as usize
}
