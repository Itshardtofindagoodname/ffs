//! Backgrounds that move: GIF and MP4 (H.264) by ourselves, everything else with ffmpeg if it is there.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use image::{AnimationDecoder, DynamicImage, RgbaImage};
use openh264::OpenH264API;
use openh264::decoder::{DecodedYUV, Decoder, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;
use crate::config::Config;
use crate::theme::Theme;
use crate::wallpaper::{self, Wallpaper};

/// Loops that come with ffs: the name, what kind it is, the video and a small picture of it. Where the nature ones
/// are from is in assets/loops/README.md, the others were painted for ffs.
pub struct Sample {
    pub name: &'static str,
    pub kind: &'static str,
    video: &'static [u8],
    pub small: &'static [u8],
}

macro_rules! sample {
    ($name:literal, $kind:literal) => {
        Sample {
            name: $name,
            kind: $kind,
            video: include_bytes!(concat!("../assets/loops/", $name, ".mp4")),
            small: include_bytes!(concat!("../assets/loops/", $name, ".jpg")),
        }
    };
}

pub static SAMPLES: [Sample; 7] = [
    sample!("northern-lights", "Nature"),
    sample!("canyon", "Nature"),
    sample!("summer-meadow", "Anime"),
    sample!("night-city", "Anime"),
    sample!("dunes", "Minimal"),
    sample!("drift", "Minimal"),
    sample!("synthwave", "Aesthetic"),
];

pub const FILES: [&str; 8] = ["mp4", "gif", "webm", "mov", "m4v", "mkv", "avi", "ogv"];
/// More frames than this do not look better behind text.
const APART: Duration = Duration::from_millis(30);
const LARGEST: u32 = 1920;
/// H.264 is decoded from memory.
const MOST: u64 = 512 * 1024 * 1024;

pub fn is_video(name: &str) -> bool {
    // The one of the desktop can be a live one, also later.
    (cfg!(windows) && name == "desktop") || is_file(name)
}

fn is_file(name: &str) -> bool {
    SAMPLES.iter().any(|s| s.name == name) || FILES.contains(&crate::preview::extension(Path::new(name)).as_str())
}

/// The videos the user has added, next to ffs.toml.
pub fn folder() -> Option<PathBuf> {
    Config::data_dir().map(|dir| dir.join("backgrounds"))
}

pub fn added() -> Vec<PathBuf> {
    let files = folder().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten();
    let mut files: Vec<_> = files.map(|f| f.path()).filter(|f| is_file(&f.to_string_lossy())).collect();
    files.sort();
    files
}

/// The small picture of a video that was added.
pub fn small(path: &Path) -> PathBuf {
    path.with_added_extension("jpg")
}

/// Copies a video to the ones that can be chosen, if ffs can play it.
pub fn add(from: &Path) -> Result<PathBuf, String> {
    let wrong = |e: &dyn std::fmt::Display| format!("Could not add {}: {e}", from.display());
    let mut first = None;
    play(&from.to_string_lossy(), &mut |_, frame| {
        first = Some(frame());
        false
    })
    .map_err(|e| wrong(&e))?;
    let first = first.ok_or_else(|| wrong(&"it has no pictures"))?;
    let folder = folder().ok_or("There is no folder for settings.")?;
    let to = folder.join(from.file_name().ok_or("not a file")?);
    std::fs::create_dir_all(&folder).map_err(|e| wrong(&e))?;
    // Copying a file onto itself would empty it.
    if to != from {
        std::fs::copy(from, &to).map_err(|e| wrong(&e))?;
    }
    let tile = DynamicImage::from(first).resize_to_fill(320, 180, image::imageops::FilterType::Triangle);
    tile.into_rgb8().save(small(&to)).map_err(|e| wrong(&e))?;
    Ok(to)
}

#[derive(Default)]
struct State {
    next: Option<RgbaImage>,
    closed: bool,
}

/// Decodes on a thread of its own, one frame ahead. While nobody takes frames, for example because the window is
/// hidden, it waits and costs nothing.
pub struct Player {
    shared: Arc<(Mutex<State>, Condvar)>,
}

impl Drop for Player {
    fn drop(&mut self) {
        lock(&self.shared.0).closed = true;
        self.shared.1.notify_all();
    }
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(|e| e.into_inner())
}

impl Player {
    /// `still` shows only the first frame.
    pub fn new(look: Wallpaper, theme: &'static Theme, still: bool, proxy: EventLoopProxy<UserEvent>) -> Self {
        let shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let ours = shared.clone();
        std::thread::spawn(move || {
            let (state, wake) = &*ours;
            let mut began = Instant::now();
            let mut last = None;
            let mut show = |at: Duration, frame: &mut dyn FnMut() -> RgbaImage| {
                if last.is_some_and(|last| at < last + APART) {
                    return !lock(state).closed;
                }
                let picture =
                    wallpaper::finish(shrink(frame(), if look.blur > 0 { 640 } else { LARGEST }), &look, theme);
                // Too late means that it goes on from here, not that it hurries.
                if last.is_none() || began + at < Instant::now() {
                    began = Instant::now().checked_sub(at).unwrap_or(began);
                }
                last = Some(at);
                let mut now = lock(state);
                while !now.closed && (now.next.is_some() || Instant::now() < began + at) {
                    now = if now.next.is_some() {
                        wake.wait(now).unwrap_or_else(|e| e.into_inner())
                    } else {
                        let wait = (began + at).saturating_duration_since(Instant::now());
                        wake.wait_timeout(now, wait).unwrap_or_else(|e| e.into_inner()).0
                    };
                }
                if now.closed {
                    return false;
                }
                now.next = Some(picture);
                drop(now);
                proxy.send_event(UserEvent::Frame).is_ok() && !still
            };
            // The readers of files panic on some that are broken.
            let played = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| play(&look.image, &mut show)));
            let played = played.unwrap_or_else(|_| Err("the file is broken".into()));
            if let Err(e) = played
                && !lock(state).closed
            {
                let e = format!("Background {}: {e}", look.image);
                let _ = proxy.send_event(UserEvent::Wallpaper(look, Err(e)));
            }
        });
        Self { shared }
    }

    pub fn take(&self) -> Option<RgbaImage> {
        let next = lock(&self.shared.0).next.take();
        if next.is_some() {
            self.shared.1.notify_all();
        }
        next
    }
}

fn shrink(picture: RgbaImage, most: u32) -> DynamicImage {
    let large = picture.width().max(picture.height()) > most;
    let picture = DynamicImage::from(picture);
    if large { picture.thumbnail(most, most) } else { picture }
}

/// Gets when a frame is due, and how to make its picture. False ends it.
type Show<'a> = dyn FnMut(Duration, &mut dyn FnMut() -> RgbaImage) -> bool + 'a;

/// Again and again, until `show` has seen enough.
fn play(name: &str, show: &mut Show) -> Result<(), String> {
    if let Some(sample) = SAMPLES.iter().find(|s| s.name == name) {
        return h264(sample.video, show).map(drop);
    }
    if name == "desktop" {
        return desktop(show);
    }
    let path = wallpaper::path(name)?;
    let extension = crate::preview::extension(&path);
    if extension == "gif" {
        return gif(&path, show);
    }
    let size = path.metadata().map_err(|e| e.to_string())?.len();
    if matches!(extension.as_str(), "mp4" | "m4v" | "mov") && size <= MOST {
        let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
        if h264(&bytes, show)? {
            return Ok(());
        }
    }
    ffmpeg(&path, show)
}

/// What a live wallpaper shows, or the picture of the desktop while there is none.
// shortcut: Windows copies each frame through memory, 20 ms of work for a Full HD screen. Windows.Graphics.Capture could
// keep it on the GPU when that is too slow for larger ones.
fn desktop(show: &mut Show) -> Result<(), String> {
    const REST: Duration = Duration::from_millis(250);
    let start = Instant::now();
    let (mut last, mut same, mut resting) = (None::<RgbaImage>, 0, false);
    loop {
        let now = Instant::now();
        // All black from the start is a window that cannot be copied.
        let seen = |picture: &RgbaImage| last.is_some() || picture.pixels().any(|p| p.0[..3] != [0; 3]);
        let Some(live) = crate::platform::live_desktop().filter(seen) else {
            if !resting {
                match wallpaper::path("desktop").and_then(|path| wallpaper::read(&path)) {
                    Ok(picture) if !show(start.elapsed(), &mut || picture.to_rgba8()) => return Ok(()),
                    // Then the last frame stays.
                    Err(e) if last.is_none() => return Err(e),
                    _ => {}
                }
                (last, resting) = (None, true);
            } else if !show(Duration::ZERO, &mut RgbaImage::default) {
                // Too early to be shown, so this only asks whether to go on.
                return Ok(());
            }
            std::thread::sleep(4 * REST);
            continue;
        };
        resting = false;
        // These programs pause behind large windows. Now and then it is shown anyway, to rest while ffs is hidden too.
        if last.as_ref() == Some(&live) && same < 4 {
            same += 1;
            std::thread::sleep(REST);
            continue;
        }
        same = 0;
        if !show(start.elapsed(), &mut || live.clone()) {
            return Ok(());
        }
        last = Some(live);
        std::thread::sleep(Duration::from_millis(40).saturating_sub(now.elapsed()));
    }
}

fn gif(path: &Path, show: &mut Show) -> Result<(), String> {
    let mut start = Duration::ZERO;
    loop {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let gif = image::codecs::gif::GifDecoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
        let mut count = 0;
        for frame in gif.into_frames() {
            let frame = frame.map_err(|e| e.to_string())?;
            // Browsers do the same with the ones that have no time.
            let lasts = match Duration::from(frame.delay()) {
                short if short < Duration::from_millis(20) => Duration::from_millis(100),
                lasts => lasts,
            };
            let mut picture = Some(frame.into_buffer());
            if !show(start, &mut || picture.take().unwrap_or_default()) {
                return Ok(());
            }
            start += lasts;
            count += 1;
        }
        match count {
            0 => return Err("it has no pictures".into()),
            1 => return Ok(()),
            _ => {}
        }
    }
}

/// Returns false for videos that need another decoder.
// shortcut: the turn that phones write next to their videos is ignored, read it from tkhd when someone needs it
fn h264(bytes: &[u8], show: &mut Show) -> Result<bool, String> {
    let Ok(file) = re_mp4::Mp4::read_bytes(bytes) else { return Ok(false) };
    let avc = |track: &&re_mp4::Track| {
        matches!(&track.trak(&file).mdia.minf.stbl.stsd.contents, re_mp4::StsdBoxContent::Avc1(_))
    };
    let Some(track) = file.tracks().values().find(avc).filter(|t| !t.samples.is_empty()) else { return Ok(false) };
    let re_mp4::StsdBoxContent::Avc1(about) = &track.trak(&file).mdia.minf.stbl.stsd.contents else { return Ok(false) };
    let about = &about.avcc;
    let time = |units: u64| Duration::from_secs_f64(units as f64 / track.timescale.max(1) as f64);
    let first = track.samples.iter().map(|s| s.composition_timestamp).min().unwrap_or(0);
    // Frames come out in the order they are shown in.
    let mut times: Vec<u64> = track.samples.iter().map(|s| (s.composition_timestamp - first).max(0) as u64).collect();
    times.sort_unstable();
    let whole = time(track.samples.iter().map(|s| s.duration).sum());

    let start = [0, 0, 0, 1];
    let mut head = Vec::new();
    for unit in about.sequence_parameter_sets.iter().chain(&about.picture_parameter_sets) {
        head.extend(start);
        head.extend(&unit.bytes);
    }
    let long = about.length_size_minus_one as usize + 1;
    let mut shown = false;
    let mut round = Duration::ZERO;
    loop {
        let options = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
        let mut decoder = Decoder::with_api_config(OpenH264API::from_source(), options).map_err(|e| e.to_string())?;
        let mut count = 0;
        let mut give = |picture: &DecodedYUV| {
            let at = round + time(times.get(count).copied().unwrap_or(0));
            count += 1;
            show(at, &mut || {
                let (w, h) = picture.dimensions();
                let mut pixels = vec![0; w * h * 4];
                picture.write_rgba8(&mut pixels);
                RgbaImage::from_raw(w as u32, h as u32, pixels).unwrap_or_default()
            })
        };
        let mut packet = head.clone();
        for sample in &track.samples {
            let from = sample.offset as usize;
            let mut rest = bytes.get(from..from.saturating_add(sample.size as usize)).ok_or("the file is cut off")?;
            while rest.len() > long {
                let size = rest[..long].iter().fold(0, |size, &b| size << 8 | b as usize);
                let end = (long + size).min(rest.len());
                packet.extend(start);
                packet.extend(&rest[long..end]);
                rest = &rest[end..];
            }
            match decoder.decode(&packet) {
                Ok(Some(picture)) => {
                    shown = true;
                    if !give(&picture) {
                        return Ok(true);
                    }
                }
                Ok(None) => {}
                // Ten bits per color for example.
                Err(_) if !shown => return Ok(false),
                Err(_) => {}
            }
            packet.clear();
        }
        for picture in decoder.flush_remaining().unwrap_or_default() {
            shown = true;
            if !give(&picture) {
                return Ok(true);
            }
        }
        if !shown {
            return Ok(false);
        }
        round += whole.max(APART);
    }
}

fn ffmpeg(path: &Path, show: &mut Show) -> Result<(), String> {
    let mut input = std::ffi::OsString::from("file:");
    input.push(path);
    let mut command = Command::new("ffmpeg");
    command.args(["-v", "error", "-stream_loop", "-1", "-i"]).arg(input);
    command.args([
        "-an",
        "-vf",
        "fps=24,scale='min(1920,iw)':-2",
        "-c:v",
        "ppm",
        "-pix_fmt",
        "rgb24",
        "-f",
        "image2pipe",
        "-",
    ]);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    crate::platform::no_window(&mut command);
    let mut child = command.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            "this kind of video needs the program ffmpeg. GIF, and MP4 with H.264, work without it".into()
        }
        _ => e.to_string(),
    })?;
    let mut out = BufReader::with_capacity(1 << 20, child.stdout.take().expect("piped"));
    let (mut frames, mut any) = (0, false);
    while let Some(picture) = ppm(&mut out) {
        any = true;
        let mut picture = Some(picture);
        if !show(Duration::from_secs(1) * frames / 24, &mut || picture.take().unwrap_or_default()) {
            break;
        }
        frames += 1;
    }
    let _ = child.kill();
    let _ = child.wait();
    if any { Ok(()) } else { Err("ffmpeg cannot read it".into()) }
}

/// The next picture that ffmpeg writes: `P6`, the size, `255`, and the pixels.
fn ppm(from: &mut impl BufRead) -> Option<RgbaImage> {
    let mut line = || {
        let mut line = String::new();
        from.read_line(&mut line).ok().filter(|&n| n > 0)?;
        Some(line.trim().to_owned())
    };
    line().filter(|l| l == "P6")?;
    let size = line()?;
    let (w, h) = size.split_once(' ')?;
    let (w, h) = (w.parse::<u32>().ok()?, h.parse::<u32>().ok()?);
    line()?;
    let mut pixels = vec![0; w as usize * h as usize * 3];
    from.read_exact(&mut pixels).ok()?;
    Some(DynamicImage::from(image::RgbImage::from_raw(w, h, pixels)?).into_rgba8())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sample_plays_and_starts_again() {
        std::thread::scope(|scope| {
            for sample in &SAMPLES {
                scope.spawn(|| {
                    let (mut times, mut size) = (Vec::new(), (0, 0));
                    play(sample.name, &mut |at, frame| {
                        if times.is_empty() {
                            size = frame().dimensions();
                        }
                        times.push(at);
                        times.len() < 200
                    })
                    .unwrap();
                    assert_eq!(size, (1280, 720), "{}", sample.name);
                    assert!(times.is_sorted_by(|a, b| a < b), "{}", sample.name);
                    // 192 frames in 8 seconds, then the first one again.
                    assert_eq!(times[192].as_millis(), 8000, "{}", sample.name);
                    assert!(image::load_from_memory(sample.small).is_ok_and(|p| p.width() == 320));
                });
            }
        });
    }

    #[test]
    fn a_gif_keeps_its_times() {
        let path = std::env::temp_dir().join(format!("ffs-{}.gif", std::process::id()));
        let frame = |shade: u8| {
            let picture = RgbaImage::from_pixel(4, 4, image::Rgba([shade, 0, 0, 255]));
            image::Frame::from_parts(picture, 0, 0, image::Delay::from_numer_denom_ms(200, 1))
        };
        let file = std::fs::File::create(&path).unwrap();
        image::codecs::gif::GifEncoder::new(file).encode_frames([frame(250), frame(10)]).unwrap();
        let mut seen = Vec::new();
        let played = play(&path.to_string_lossy(), &mut |at, frame| {
            seen.push((at.as_millis(), frame().get_pixel(0, 0)[0] > 100));
            seen.len() < 3
        });
        std::fs::remove_file(&path).unwrap();
        assert_eq!((played, seen), (Ok(()), vec![(0, true), (200, false), (400, true)]));
    }

    #[test]
    fn pictures_from_ffmpeg_are_cut_apart() {
        let mut out = &b"P6\n2 1\n255\n\x01\x02\x03\x0a\x05\x06P6\n1 1\n255\n\x07\x08\x09P6\n9 9\n255\n\x01"[..];
        assert_eq!(ppm(&mut out).unwrap().into_raw(), [1, 2, 3, 255, 10, 5, 6, 255]);
        assert_eq!(ppm(&mut out).unwrap().into_raw(), [7, 8, 9, 255]);
        assert!(ppm(&mut out).is_none());
    }

    #[test]
    fn broken_and_missing_files_say_so() {
        assert!(play("no/such.gif", &mut |_, _| true).is_err());
        assert!(h264(b"not a video", &mut |_, _| true).is_ok_and(|played| !played));
    }
}
