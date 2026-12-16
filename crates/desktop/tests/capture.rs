#![cfg(target_os = "linux")]
use highdive_desktop::capture::ScreenStream;
use std::{
    io::{self, BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    process::{Command, Stdio},
    time::Instant,
};

#[test]
#[ignore = "requires an isolated PipeWire test node and colour driver"]
fn colour_latency() -> io::Result<()> {
    let mut child = Command::new("xvfb-run")
        .args([
            "-a",
            "-s",
            "-screen 0 800x600x24 -nolisten tcp",
            "timeout",
            "15",
        ])
        .arg(std::env::var_os("COLOUR_SOURCE").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut paint = child.stdin.take().unwrap();
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
    let node = line.trim().parse().unwrap();
    let socket = UnixStream::connect(
        std::path::Path::new(&std::env::var_os("XDG_RUNTIME_DIR").unwrap()).join("pipewire-0"),
    )?;
    let mut stream = ScreenStream::connect(socket.into(), node)?;
    let result = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()?
        .block_on(async {
            let mut samples = Vec::new();
            for i in 0..=20 {
                let red = i % 2 == 0;
                let start = Instant::now();
                paint.write_all(if red { b"r" } else { b"b" })?;
                let frame = stream
                    .capture_matching(|f| {
                        let center = ((f.height / 2 * f.width + f.width / 2) * 4) as usize;
                        f.pixels[center..center + 3] == if red { [0, 0, 255] } else { [255, 0, 0] }
                    })
                    .await?;
                let elapsed = start.elapsed();
                if i > 0 {
                    samples.push(elapsed);
                }
                assert_eq!((frame.width, frame.height), (800, 600));
            }
            samples.sort_unstable();
            println!(
                "20 toggles median {:?} p90 {:?}",
                (samples[9] + samples[10]) / 2,
                samples[17]
            );
            Ok(())
        });
    drop(paint);
    child.wait()?;
    result
}
