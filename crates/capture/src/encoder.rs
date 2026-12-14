//! H.264 encoding with the hardware encoder of the Mac.

use apple_cf::{cm::CMTime, iosurface::IOSurface};
use videotoolbox::{compression::ProfileLevel, prelude::*};

/// The pictures per second the encoder is told to expect.
pub(crate) const FRAME_RATE: i32 = 30;

/// Bits per second: generous, because a local network has room and text should stay sharp.
const BIT_RATE: i32 = 12_000_000;

/// What separates the units of an H.264 stream in the form the decoder reads.
const START_CODE: [u8; 4] = [0, 0, 0, 1];

/// The unit type of a picture that does not depend on earlier ones.
const KEY_PICTURE: u8 = 5;

/// One encoding session for pictures of a fixed size.
pub struct Encoder {
  session: CompressionSession,
  pictures: i64,
}

/// Encoding of surfaces.
impl Encoder {
  /// Prepares the hardware encoder for BGRA surfaces of the given size.
  pub fn new(width: usize, height: usize) -> Result<Self, String> {
    let side = |length: usize| i32::try_from(length).map_err(|_| "The display is too large to encode".to_string());
    let session = CompressionSession::builder(side(width)?, side(height)?, Codec::H264)
      .with_real_time(true)
      // The decoder reads this profile without delay, and without reordering a picture can be shown as soon as it arrives.
      .with_profile_level(ProfileLevel::H264BaselineAutoLevel)
      .with_allow_frame_reordering(false)
      .with_average_bit_rate(BIT_RATE)
      .with_expected_frame_rate(f64::from(FRAME_RATE))
      .with_max_keyframe_interval(FRAME_RATE * 4)
      .build()
      .map_err(|error| format!("Could not start the video encoder: {error}"))?;
    Ok(Self { session, pictures: 0 })
  }

  /// Encodes one picture into an Annex B unit that carries its parameter sets when a decoder can start with it.
  pub fn encode(&mut self, surface: &IOSurface) -> Result<Vec<u8>, String> {
    let failed = |error: String| format!("Could not encode the screen: {error}");
    let frame = self.session.encode(surface, CMTime::new(self.pictures, FRAME_RATE)).map_err(|error| failed(error.to_string()))?;
    self.pictures += 1;
    // The encoder may drop a picture, which leaves nothing to send.
    let Some(sample) = frame.cm_sample_buffer() else {
      return Ok(Vec::new());
    };
    let format = sample.format_description().ok_or_else(|| failed("no format description".into()))?;
    let sets = format.video_parameter_sets().map_err(|status| failed(format!("status {status}")))?;
    let header = usize::try_from(sets.nal_unit_header_length).unwrap_or(4);

    // The encoder writes each unit after its length; the decoder wants a start code instead.
    let mut units = Vec::new();
    let mut rest = frame.data.as_slice();
    while rest.len() > header {
      let length = rest[..header].iter().fold(0, |length, &byte| (length << 8) | usize::from(byte));
      let unit = rest.get(header..header + length).ok_or_else(|| failed("a unit is cut short".into()))?;
      units.push(unit);
      rest = &rest[header + length..];
    }
    let mut stream = Vec::with_capacity(frame.data.len() + 128);
    if units.iter().any(|unit| unit.first().is_some_and(|byte| byte & 0x1f == KEY_PICTURE)) {
      for set in &sets.parameter_sets {
        stream.extend_from_slice(&START_CODE);
        stream.extend_from_slice(set);
      }
    }
    for unit in units {
      stream.extend_from_slice(&START_CODE);
      stream.extend_from_slice(unit);
    }
    Ok(stream)
  }
}
