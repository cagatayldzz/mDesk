//! Encoding with the hardware encoder and decoding again. No screen and no permission are needed.

use apple_cf::iosurface::IOSurface;
use ws_capture::{Decoder, Encoder};

/// Pictures survive the round trip with their size and roughly their color, starting with the first one.
#[test]
fn pictures_survive_encoding_and_decoding() {
  let (width, height) = (640, 480);
  let surface = IOSurface::create(width, height, u32::from_be_bytes(*b"BGRA"), 4).unwrap();
  let mut encoder = Encoder::new(width, height).unwrap();
  let mut decoder = Decoder::new().unwrap();
  for _ in 0..3 {
    let unit = encoder.encode(&surface).unwrap();
    let picture = decoder.decode(&unit).unwrap().expect("every unit holds a picture");
    assert_eq!((picture.width, picture.height), (640, 480));
    // A new surface is black.
    let pixel = &picture.bgra[..4];
    assert!(pixel[..3].iter().all(|&channel| channel < 24), "{pixel:?}");
  }
}
