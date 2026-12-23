//! One frame out of a video, for a library to show it by.
//!
//! An mpv core of its own, with no window, no sound and no read-ahead, that
//! opens the stream part of the way in, decodes one picture into memory and
//! goes away. The software render API draws it, so it needs no OpenGL context
//! and runs on any thread.
//!
//! What it costs is what it downloads: the block with the header, the one with
//! the index, and the one with the picture. Seeks land on the nearest keyframe
//! rather than the exact time, which would decode — and download — everything
//! from there on.

use std::ffi::{c_int, c_void};
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use libmpv2::Mpv;
use libmpv2::events::Event;
use pstr_core::details::{FRAME_AT, is_blank_rgbx};
use pstr_stream::VideoStream;
use pstr_stream::files::FrameGrabber;
use tokio::runtime::Runtime;

use crate::error::{Error, Result};
use crate::protocol;
use crate::registry::StreamRegistry;

/// How wide a frame is drawn: what a card's picture is scaled to.
const WIDTH: i64 = 640;
/// Upright video is bounded by this instead.
const MAX_HEIGHT: i64 = 640;

/// How long to wait for a file to open, and then for each picture. A slow
/// connection may need most of it; a file mpv cannot make sense of would need
/// for ever.
const PATIENCE: Duration = Duration::from_secs(45);

/// The desktop's [`FrameGrabber`].
pub struct Frames {
    runtime: Arc<Runtime>,
}

impl Frames {
    /// `runtime` is where the reads run, as for [`crate::Player`].
    pub fn new(runtime: Arc<Runtime>) -> Self {
        Self { runtime }
    }
}

#[async_trait]
impl FrameGrabber for Frames {
    async fn grab(&self, video: VideoStream) -> pstr_stream::Result<Option<Vec<u8>>> {
        let runtime = Arc::clone(&self.runtime);
        let failed =
            |error: Box<dyn std::error::Error + Send + Sync>| pstr_stream::Error::Source(error);
        self.runtime
            .spawn_blocking(move || {
                let Some(frame) = grab(runtime, video)? else {
                    return Ok(None);
                };
                Ok(frame.encode())
            })
            .await
            .map_err(|error| failed(Box::new(error)))?
            .map_err(|error: Error| failed(Box::new(error)))
    }
}

/// A decoded picture, four bytes a pixel, the last of them unused.
struct Frame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Frame {
    fn encode(&self) -> Option<Vec<u8>> {
        let rgb: Vec<u8> = self
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, _]| [r, g, b])
            .collect();
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88)
            .encode(
                &rgb,
                self.width,
                self.height,
                image::ExtendedColorType::Rgb8,
            )
            .inspect_err(|error| tracing::debug!("encode a frame: {error}"))
            .ok()?;
        Some(out)
    }
}

/// What came of waiting.
enum Waited {
    Ready,
    /// The file ended or would not open: it has no picture to give.
    Over,
}

fn grab(runtime: Arc<Runtime>, video: VideoStream) -> Result<Option<Frame>> {
    let registry = StreamRegistry::new(runtime);
    let mpv = Mpv::with_initializer(|init| {
        for (name, value) in [
            ("vo", "libmpv"),
            ("ao", "null"),
            ("aid", "no"),
            ("sid", "no"),
            ("hwdec", "no"),
            ("pause", "yes"),
            ("cache", "no"),
            ("demuxer-readahead-secs", "0"),
            ("hr-seek", "no"),
            ("force-window", "no"),
            ("osd-level", "0"),
            ("load-scripts", "no"),
            // A cover inside the file is not a frame of it.
            ("audio-display", "no"),
            // Past the end of a short clip, hold the last frame.
            ("keep-open", "yes"),
        ] {
            init.set_property(name, value)?;
        }
        init.set_property("start", format!("{}%", FRAME_AT[0] * 100.0))?;
        Ok(())
    })?;
    protocol::register(&mpv, &registry)?;
    // After the core, so it is freed first; before the file, which would
    // otherwise find no output and drop the video track.
    let canvas = Canvas::new(&mpv)?;

    let handle = registry.publish(video);
    mpv.command("loadfile", &[&handle.url()])?;
    if let Waited::Over = wait(&mpv, |event| matches!(event, Event::PlaybackRestart))? {
        return Ok(None);
    }

    let mut kept: Option<Frame> = None;
    for (attempt, fraction) in FRAME_AT.into_iter().enumerate() {
        if attempt > 0 {
            let percent = format!("{}", fraction * 100.0);
            if mpv
                .command("seek", &[&percent, "absolute-percent+keyframes"])
                .is_err()
            {
                break;
            }
            if let Waited::Over = wait(&mpv, |event| matches!(event, Event::PlaybackRestart))? {
                break;
            }
        }
        let Some(frame) = canvas.draw(&mpv)? else {
            break;
        };
        if !is_blank_rgbx(&frame.pixels) {
            return Ok(Some(frame));
        }
        // A video that is plain all through is still better shown than not.
        kept.get_or_insert(frame);
    }
    Ok(kept)
}

/// Handle events until `done`, the end of the file, or patience runs out.
fn wait(mpv: &Mpv, done: impl Fn(&Event<'_>) -> bool) -> Result<Waited> {
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
        match mpv.wait_event(0.25) {
            Some(Ok(Event::EndFile(_) | Event::Shutdown)) => return Ok(Waited::Over),
            Some(Ok(event)) if done(&event) => return Ok(Waited::Ready),
            // mpv reports a file it cannot open as an error on the queue.
            Some(Err(_)) => return Ok(Waited::Over),
            _ => {}
        }
    }
    Err(Error::TimedOut)
}

/// mpv drawing into memory.
struct Canvas {
    context: NonNull<libmpv2_sys::mpv_render_context>,
}

impl Canvas {
    fn new(mpv: &Mpv) -> Result<Self> {
        let mut params = [
            libmpv2_sys::mpv_render_param {
                type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                data: libmpv2_sys::MPV_RENDER_API_TYPE_SW.as_ptr() as *mut c_void,
            },
            libmpv2_sys::mpv_render_param {
                type_: 0,
                data: std::ptr::null_mut(),
            },
        ];
        let mut context: *mut libmpv2_sys::mpv_render_context = std::ptr::null_mut();
        // SAFETY: the core is live, and the parameters are only read during the
        // call. `grab` drops the canvas before the core.
        let status = unsafe {
            libmpv2_sys::mpv_render_context_create(
                &raw mut context,
                mpv.ctx.as_ptr(),
                params.as_mut_ptr(),
            )
        };
        if status < 0 {
            return Err(Error::Mpv(libmpv2::Error::Raw(status)));
        }
        Ok(Self {
            context: NonNull::new(context).ok_or(Error::RenderContext)?,
        })
    }

    /// The picture on screen, scaled to a card. `None` for a file that has
    /// none.
    fn draw(&self, mpv: &Mpv) -> Result<Option<Frame>> {
        // As shown rather than as stored: turned upright, and with the pixels
        // of an anamorphic film made square.
        let (Ok(shown_width), Ok(shown_height)) = (
            mpv.get_property::<i64>("dwidth"),
            mpv.get_property::<i64>("dheight"),
        ) else {
            return Ok(None);
        };
        if shown_width <= 0 || shown_height <= 0 {
            return Ok(None);
        }
        let mut width = WIDTH.min(shown_width);
        let mut height = (width * shown_height / shown_width).max(1);
        if height > MAX_HEIGHT {
            height = MAX_HEIGHT;
            width = (height * shown_width / shown_height).max(1);
        }

        self.wait_for_frame()?;
        // mpv asks for a stride it can write vectors to.
        let stride = (width as usize * 4).next_multiple_of(64);
        let mut buffer = vec![0u8; stride * height as usize + 64];
        let offset = buffer.as_ptr().align_offset(64);
        let mut size: [c_int; 2] = [width as c_int, height as c_int];
        let mut stride_param = stride;
        let mut block: c_int = 0;
        let mut params = [
            libmpv2_sys::mpv_render_param {
                type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_mut_ptr().cast(),
            },
            libmpv2_sys::mpv_render_param {
                type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                data: c"rgb0".as_ptr() as *mut c_void,
            },
            libmpv2_sys::mpv_render_param {
                type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                data: (&raw mut stride_param).cast(),
            },
            libmpv2_sys::mpv_render_param {
                type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                data: buffer[offset..].as_mut_ptr().cast(),
            },
            // Draw it now, not at the time it would be shown.
            libmpv2_sys::mpv_render_param {
                type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_BLOCK_FOR_TARGET_TIME,
                data: (&raw mut block).cast(),
            },
            libmpv2_sys::mpv_render_param {
                type_: 0,
                data: std::ptr::null_mut(),
            },
        ];
        // SAFETY: the context is live. The buffer holds `height` rows of
        // `stride` bytes from `offset`, which is at most 63, and outlives the
        // call, as every other parameter does.
        let status = unsafe {
            libmpv2_sys::mpv_render_context_render(self.context.as_ptr(), params.as_mut_ptr())
        };
        if status < 0 {
            return Err(Error::Mpv(libmpv2::Error::Raw(status)));
        }
        let pixels = buffer[offset..]
            .chunks_exact(stride)
            .take(height as usize)
            .flat_map(|row| &row[..width as usize * 4])
            .copied()
            .collect();
        Ok(Some(Frame {
            width: width as u32,
            height: height as u32,
            pixels,
        }))
    }

    /// Wait for the picture itself, which mpv hands over a moment after it says
    /// playback is where it was asked to be.
    fn wait_for_frame(&self) -> Result<()> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            // SAFETY: the context is live; the call may be made from any thread.
            let flags = unsafe { libmpv2_sys::mpv_render_context_update(self.context.as_ptr()) };
            if flags & u64::from(libmpv2_sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0 {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // Whatever it has is drawn: a still picture redraws without saying so.
        Ok(())
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: created here, freed once, while the core is still alive.
        unsafe { libmpv2_sys::mpv_render_context_free(self.context.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{stream_of, test_runtime};

    /// Uncompressed video, written here rather than kept as a fixture: five
    /// seconds, the first of them black and the rest a grey ramp.
    fn clip(width: usize, height: usize) -> Vec<Vec<u8>> {
        const RATE: usize = 10;
        let mut bytes =
            format!("YUV4MPEG2 W{width} H{height} F{RATE}:1 Ip A1:1 C420jpeg\n").into_bytes();
        for frame in 0..5 * RATE {
            bytes.extend_from_slice(b"FRAME\n");
            for at in 0..width * height {
                bytes.push(if frame < RATE {
                    0
                } else {
                    (at % width * 255 / width) as u8
                });
            }
            bytes.extend(std::iter::repeat_n(128u8, width * height / 2));
        }
        bytes.chunks(64 * 1024).map(<[u8]>::to_vec).collect()
    }

    fn grabbed(blocks: Vec<Vec<u8>>) -> Option<image::DynamicImage> {
        let runtime = test_runtime();
        let stream = stream_of(&runtime, blocks);
        let frames = Frames::new(Arc::clone(&runtime));
        let bytes = runtime.block_on(frames.grab(stream)).expect("grab")?;
        assert!(pstr_core::details::is_picture(&bytes));
        Some(image::load_from_memory(&bytes).expect("a picture"))
    }

    #[test]
    fn a_frame_past_the_black_start_is_taken() {
        let picture = grabbed(clip(320, 180)).expect("a frame").to_luma8();
        assert_eq!((picture.width(), picture.height()), (320, 180));
        let (left, right) = (picture.get_pixel(10, 90)[0], picture.get_pixel(310, 90)[0]);
        assert!(left < 40 && right > 200, "{left} to {right}");
    }

    #[test]
    fn a_large_frame_is_drawn_at_a_cards_size() {
        let wide = grabbed(clip(1280, 720)).expect("a frame");
        assert_eq!((wide.width(), wide.height()), (640, 360));
        let upright = grabbed(clip(720, 1280)).expect("a frame");
        assert_eq!((upright.width(), upright.height()), (360, 640));
    }

    #[test]
    fn a_file_that_is_no_video_has_no_frame() {
        assert!(grabbed(vec![vec![7u8; 5000]]).is_none());
    }
}
