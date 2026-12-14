//! H.264 decoding into the pixels the interface draws.

use openh264::{decoder::Decoder as H264, formats::YUVSource as _};

/// A decoded picture, four bytes a pixel in blue, green, red, alpha order.
pub struct Picture {
  /// Pixels across.
  pub width: u32,
  /// Pixels down.
  pub height: u32,
  /// The pixels, row after row without gaps.
  pub bgra: Vec<u8>,
}

/// One decoding session: pictures depend on the ones before them, so each connection has its own.
pub struct Decoder {
  h264: H264,
}

/// Decoding of received pictures.
impl Decoder {
  /// Starts a decoder.
  pub fn new() -> Result<Self, String> {
    Ok(Self { h264: H264::new().map_err(|error| format!("Could not start the video decoder: {error}"))? })
  }

  /// Decodes the next unit of the stream. `None` when it holds no complete picture.
  pub fn decode(&mut self, unit: &[u8]) -> Result<Option<Picture>, String> {
    let decoded = self.h264.decode(unit).map_err(|error| format!("Could not decode the picture: {error}"))?;
    let Some(picture) = decoded else {
      return Ok(None);
    };
    let (width, height) = picture.dimensions();
    let mut pixels = vec![0; width * height * 4];
    picture.write_rgba8(&mut pixels);
    // The interface wants blue first.
    for pixel in pixels.as_chunks_mut::<4>().0 {
      pixel.swap(0, 2);
    }
    Ok(Some(Picture { width: width as u32, height: height as u32, bgra: pixels }))
  }
}
