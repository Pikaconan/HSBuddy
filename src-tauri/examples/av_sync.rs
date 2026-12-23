//! Windows-only capture fixture for tests/check-av.py. The moving bars never
//! sample the desktop. Use --tone to play a quiet tick every two seconds.
#[cfg(not(windows))]
fn main() {
    eprintln!("This fixture requires Windows.");
}

#[cfg(windows)]
fn main() {
    fixture::run();
}

#[cfg(windows)]
#[path = "support/metrics.rs"]
mod metrics;

#[cfg(windows)]
mod fixture {
    use hearthlens_lib::recorder::RecorderManager;
    use std::sync::{mpsc, Arc, OnceLock};
    use std::time::{Duration, Instant};
    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Graphics::Gdi::*,
            Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC},
            UI::WindowsAndMessaging::*,
        },
    };

    const W: usize = 640;
    const H: usize = 360;
    const FPS: u32 = 60;
    const RATE: u32 = 48000;

    fn waveform(seconds: u32) -> Vec<u8> {
        let len = seconds * RATE * 2;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + len).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16u32.to_le_bytes());
        wav.extend([1, 0, 1, 0]);
        wav.extend(RATE.to_le_bytes());
        wav.extend((RATE * 2).to_le_bytes());
        wav.extend([2, 0, 16, 0]);
        wav.extend(b"data");
        wav.extend(len.to_le_bytes());
        for i in 0..seconds * RATE {
            let t = (i % (2 * RATE)) as f64 / RATE as f64 - 1.0;
            let sample = if (0.0..0.08).contains(&t) {
                480.0 * (std::f64::consts::TAU * 880.0 * t).sin()
            } else {
                0.0
            };
            wav.extend((sample as i16).to_le_bytes());
        }
        wav
    }

    fn paint(buf: &mut [u32], frame: u32) {
        for (y, row) in buf.chunks_exact_mut(W).enumerate() {
            for (x, color) in row.iter_mut().enumerate() {
                let a = (x as u32 + frame * 7) ^ (y as u32 + frame * 3);
                let b = ((x / 23 + y / 13) as u32 + frame) * 33;
                *color = 0xff000000 | ((a & 255) << 16) | ((b & 255) << 8) | ((a + b) & 255);
            }
            if y < 32 {
                // LSB first, plus a white reference and a black reference.
                for (bit, cell) in row.chunks_exact_mut(32).take(18).enumerate() {
                    let white = bit == 16 || (bit < 16 && frame & (1 << bit) != 0);
                    cell.fill(if white { 0xffffffff } else { 0xff000000 });
                }
            }
        }
    }

    pub fn run() {
        let args: Vec<_> = std::env::args().collect();
        let tone = args.iter().any(|s| s == "--tone");
        let codec = if args.iter().any(|s| s == "--hevc") {
            "hevc"
        } else {
            "h264"
        };
        let seconds = args
            .iter()
            .position(|s| s == "--seconds")
            .map(|n| args[n + 1].parse::<u32>().unwrap())
            .unwrap_or(16);
        assert!(
            (6..=600).contains(&seconds) && seconds % 2 == 0,
            "use an even number of seconds from 6 to 600"
        );
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("av-{}-{}.mp4", codec, uuid::Uuid::new_v4()));
        let epoch = Arc::new(OnceLock::<Instant>::new());
        let started = epoch.clone();
        let (tx, rx) = mpsc::channel();
        let (done, stop) = mpsc::channel();
        // The UI thread owns the window, DC and pixel storage throughout capture.
        let worker = std::thread::spawn(move || unsafe {
            let _ = SetProcessDPIAware();
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                w!("STATIC"),
                w!("HearthLens AV fixture"),
                WS_POPUP,
                16,
                24,
                1280,
                720,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            // DWM clips GDI output outside the desktop, even for WGC. Keep the
            // source behind other applications and never transfer input focus.
            SetWindowPos(
                hwnd,
                HWND_BOTTOM,
                16,
                24,
                1280,
                720,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .unwrap();
            let dc = GetDC(hwnd);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = W as i32;
            bmi.bmiHeader.biHeight = -(H as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            let mut pixels = vec![0; W * H];
            let mut previous = None;
            let mut msg = MSG::default();
            tx.send(hwnd.0 as isize).unwrap();
            let mut count = 0;
            while matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                let frame = started
                    .get()
                    .map_or(0, |t| (t.elapsed().as_secs_f64() * FPS as f64) as u32);
                if previous != Some(frame) {
                    paint(&mut pixels, frame);
                    assert!(
                        StretchDIBits(
                            dc,
                            0,
                            0,
                            1280,
                            720,
                            0,
                            0,
                            W as i32,
                            H as i32,
                            Some(pixels.as_ptr().cast()),
                            &bmi,
                            DIB_RGB_COLORS,
                            SRCCOPY
                        ) > 0
                    );
                    let text = format!("Frame {frame:05}    {codec}    60 Hz");
                    let _ = TextOutW(dc, 24, 84, &text.encode_utf16().collect::<Vec<_>>());
                    let _ = GdiFlush();
                    count += 1;
                    previous = Some(frame);
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            ReleaseDC(hwnd, dc);
            DestroyWindow(hwnd).unwrap();
            count
        });
        let wave = tone.then(|| waveform(seconds));
        let mut recorder = RecorderManager::default();
        let window = rx.recv().unwrap();
        let source_only = args.iter().any(|s| s == "--source-only");
        if !source_only {
            let status = recorder
                .start(
                    window,
                    std::process::id(),
                    path.clone(),
                    "native60",
                    codec,
                    "PLAYING",
                )
                .unwrap();
            println!(
                "codec={} audio={} zero_copy={}",
                status.codec, status.has_audio, status.zero_copy
            );
        }
        let audio = wave.map(|wave| {
            let epoch = epoch.clone();
            std::thread::spawn(move || {
                epoch.set(Instant::now()).unwrap();
                // Synchronous playback keeps the in-memory PCM buffer alive.
                unsafe {
                    PlaySoundW(
                        PCWSTR(wave.as_ptr().cast()),
                        None,
                        SND_MEMORY | SND_NODEFAULT | SND_SYNC,
                    )
                    .as_bool()
                }
            })
        });
        if !tone {
            epoch.set(Instant::now()).unwrap();
        }
        while epoch.get().is_none() {
            std::thread::yield_now();
        }
        let start = epoch.get().unwrap();
        let (cpu, mut peak) = super::metrics::metrics();
        for second in 1..=seconds {
            std::thread::sleep(Duration::from_secs(second as u64).saturating_sub(start.elapsed()));
            peak = peak.max(super::metrics::metrics().1);
            if let Some(m) = recorder.fps_metrics() {
                println!(
                    "{second}s source={:.1} encoded={:.1} dropped={}",
                    m.game_fps, m.encode_fps, m.dropped_frames
                );
            }
        }
        let cpu_percent =
            100.0 * (super::metrics::metrics().0 - cpu) / start.elapsed().as_secs_f64();
        println!(
            "cpu={cpu_percent:.2}% sampled_working_set={:.1}MiB",
            peak as f64 / 1048576.
        );
        let result = recorder.stop();
        done.send(()).unwrap();
        let count = worker.join().unwrap();
        if let Some(audio) = audio {
            println!("tone={}", audio.join().unwrap());
        }
        if source_only {
            println!("painted={count}");
            return;
        }
        let info = result.unwrap().unwrap();
        println!(
            "painted={count} bytes={} file={}",
            info.file_size_bytes,
            path.display()
        );
    }
}
