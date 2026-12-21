//! Capturing the main display with ScreenCaptureKit.

use crate::encoder::{Encoder, FRAME_RATE};
use apple_cf::{cm::CMTime, iosurface::IOSurface};
use screencapturekit::prelude::*;
use std::{
  any::Any,
  sync::{Arc, Condvar, Mutex, MutexGuard},
  thread,
};
use ws_link::{ScreenSource, VideoSink};

/// The longest side that is sent; a Retina display is scaled down to it, which keeps decoding fast.
const LONGEST_SIDE: u32 = 1920;

/// What to tell the person when macOS does not let the app see the screen.
const PERMISSION_HINT: &str =
  "Allow screen recording in System Settings → Privacy & Security → Screen & System Audio Recording, then restart the app";

/// The newest captured surface that is not encoded yet.
#[derive(Default)]
struct Latest {
  surface: Option<IOSurface>,
  stopped: bool,
}

/// The slot between the capture callback and the encoding thread.
#[derive(Default)]
struct Slot {
  latest: Mutex<Latest>,
  changed: Condvar,
}

/// Access to the slot.
impl Slot {
  /// Lock it, also after a panic elsewhere: it stays valid between operations.
  fn lock(&self) -> MutexGuard<'_, Latest> {
    self.latest.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
  }

  /// Ask the encoding thread to end.
  fn stop(&self) {
    self.lock().stopped = true;
    self.changed.notify_all();
  }

  /// Wait for a surface, or for the end.
  fn take(&self) -> Option<IOSurface> {
    let mut latest = self.lock();
    loop {
      if latest.stopped {
        return None;
      }
      if let Some(surface) = latest.surface.take() {
        return Some(surface);
      }
      latest = self.changed.wait(latest).unwrap_or_else(|poisoned| poisoned.into_inner());
    }
  }
}

/// Receives the frames of the capture stream.
struct Frames(Arc<Slot>);

/// The capture callback.
impl SCStreamOutputTrait for Frames {
  /// Keep only the newest changed picture; skipping one here is safe because it is not encoded yet.
  fn did_output_sample_buffer(&self, sample: CMSampleBuffer, kind: SCStreamOutputType) {
    if !matches!(kind, SCStreamOutputType::Screen) {
      return;
    }
    // A sample without a surface means that nothing on the screen changed.
    let Some(surface) = sample.pixel_buffer().and_then(|buffer| buffer.io_surface()) else {
      return;
    };
    self.0.lock().surface = Some(surface);
    self.0.changed.notify_all();
  }
}

/// A running capture; dropping it stops it.
struct Capture {
  stream: SCStream,
  slot: Arc<Slot>,
}

/// Stopping the capture.
impl Drop for Capture {
  /// Stop macOS from recording and let the encoding thread end.
  fn drop(&mut self) {
    if let Err(error) = self.stream.stop_capture() {
      eprintln!("Could not stop the screen capture: {error}");
    }
    self.slot.stop();
  }
}

/// Fit a display into the limit, keeping its shape. Video needs even sizes.
fn fitted(width: u32, height: u32) -> (u32, u32) {
  let longest = width.max(height).max(1);
  let target = longest.min(LONGEST_SIDE);
  let scaled = |side: u32| ((u64::from(side) * u64::from(target) / u64::from(longest)) as u32 & !1).max(2);
  (scaled(width), scaled(height))
}

/// The running copies of this app. Leaving their windows out of the picture keeps a viewer that runs on this Mac, or one that
/// this Mac is watching in return, from repeating the screen inside itself without end.
fn own_applications(applications: &[SCRunningApplication]) -> Vec<&SCRunningApplication> {
  let process = i32::try_from(std::process::id()).ok();
  let is_this = |application: &SCRunningApplication| Some(application.process_id()) == process;
  // Other copies are recognized by the bundle identifier, which a binary started outside a bundle does not have.
  let identifier = applications
    .iter()
    .find(|application| is_this(application))
    .map(SCRunningApplication::bundle_identifier)
    .filter(|identifier| !identifier.is_empty());
  applications
    .iter()
    .filter(|application| is_this(application) || identifier.as_ref().is_some_and(|own| application.bundle_identifier() == *own))
    .collect()
}

/// Whether macOS lets this app see the screen. It only lists the displays and captures nothing, but it is what makes macOS ask the
/// person the first time. The answer can take as long as the person does, so it belongs on a background thread. The message says
/// what to do about a refusal.
pub fn screen_access() -> Result<(), String> {
  let failed = |error: String| format!("Could not reach the screen: {error}. {PERMISSION_HINT}.");
  let content = SCShareableContent::get().map_err(|error| failed(error.to_string()))?;
  if content.displays().is_empty() {
    return Err(failed("there is no display".into()));
  }
  Ok(())
}

/// The main display of this Mac.
pub struct MainDisplay;

/// Capturing it.
impl ScreenSource for MainDisplay {
  /// Start recording and encoding into the sink.
  fn start(&self, sink: VideoSink) -> Result<Box<dyn Any>, String> {
    let failed = |error: String| format!("Could not capture the screen: {error}. {PERMISSION_HINT}.");
    let content = SCShareableContent::get().map_err(|error| failed(error.to_string()))?;
    let display = content.displays().into_iter().next().ok_or_else(|| failed("there is no display".into()))?;
    let applications = content.applications();
    let filter = SCContentFilter::create()
      .with_display(&display)
      .with_excluding_applications(&own_applications(&applications), &[])
      .build()
      .map_err(|error| failed(error.to_string()))?;
    // The display reports points; a Retina display has twice as many pixels, up to the limit.
    let (width, height) = fitted(display.width() * 2, display.height() * 2);
    let configuration = SCStreamConfiguration::new()
      .with_width(width)
      .with_height(height)
      .with_pixel_format(PixelFormat::BGRA)
      .with_shows_cursor(true)
      .with_minimum_frame_interval(&CMTime::new(1, FRAME_RATE))
      // Room for the surface being encoded and the one waiting.
      .with_queue_depth(5);
    let mut encoder = Encoder::new(width as usize, height as usize)?;
    let slot = Arc::new(Slot::default());
    let mut stream = SCStream::new(&filter, &configuration).map_err(|error| failed(error.to_string()))?;
    stream.add_output_handler(Frames(slot.clone()), SCStreamOutputType::Screen).map_err(|error| failed(error.to_string()))?;
    stream.start_capture().map_err(|error| failed(error.to_string()))?;

    let waiting = slot.clone();
    thread::Builder::new()
      .name("encoder".into())
      .spawn(move || {
        // `send` waits while the network is behind, and meanwhile the slot collects only the newest picture.
        while let Some(surface) = waiting.take() {
          match encoder.encode(&surface) {
            Ok(picture) if picture.is_empty() => {}
            Ok(picture) => {
              if !sink.send(picture) {
                break;
              }
            }
            // Dropping the sink ends the viewer's session, which is better than a silently frozen picture.
            Err(error) => {
              eprintln!("{error}");
              break;
            }
          }
        }
      })
      .map_err(|error| failed(error.to_string()))?;
    Ok(Box::new(Capture { stream, slot }))
  }
}
