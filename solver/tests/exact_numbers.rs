//! Every build reads a model's numbers exactly (the closest double to the decimal written), so the
//! command line, the desktop app and the browser build analyse the same model. A number read one bit
//! off once moved a mesh cut by 0.06 mm on a real model and made the app and the command line differ.

#[test]
fn numbers_are_read_exactly() {
    // Many numbers of 17 significant digits, as coordinates are written: each read as the closest double.
    let mut x: u64 = 0x2545_f491_4f6c_dd1d;
    let mut wrong = Vec::new();
    for _ in 0..200_000 {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        let mantissa = 10_000_000_000_000_000 + x % 90_000_000_000_000_000;
        let exponent = (x >> 59) as i32 - 14;
        let text = format!("{mantissa}e{exponent}");
        let exact: f64 = text.parse().unwrap();
        let read: f64 = serde_json::from_str(&text).unwrap();
        if read.to_bits() != exact.to_bits() {
            wrong.push(text);
        }
    }
    assert!(
        wrong.is_empty(),
        "{} read inexactly, e.g. {:?}",
        wrong.len(),
        &wrong[..wrong.len().min(3)]
    );
}
