//! OCR of a small region. Only a bounded, in-memory crop crosses the process boundary.
use crate::{image::Image, tools::Region};
use highdive_desktop::{capture::filter::Rect, coords};
use highdive_voice::models::Ocr;
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Area {
    Pixels(Region),
    Element(Rect),
    Focused,
}

impl Area {
    /// Pixels of the model's picture, in the full capture it was shrunk from.
    pub(crate) fn on_buffer(self, stream: &coords::Stream) -> Self {
        match self {
            Area::Pixels(r) => {
                Area::Pixels(r.scaled(f64::from(stream.buffer.0) / f64::from(stream.model.0)))
            }
            other => other,
        }
    }
}

pub(crate) fn crop(
    image: &Image,
    area: Area,
    logical: coords::Rect,
    focused: Rect,
) -> Option<Image> {
    let sx = f64::from(image.width) / logical.w;
    let sy = f64::from(image.height) / logical.h;
    let pixels = |r: Rect| Region {
        x: (f64::from(r.x) - logical.x) * sx,
        y: (f64::from(r.y) - logical.y) * sy,
        w: f64::from(r.width) * sx,
        h: f64::from(r.height) * sy,
    };
    let r = match area {
        Area::Pixels(r) => r,
        Area::Element(bounds) => pixels(bounds),
        Area::Focused => return None,
    };
    let window = pixels(focused);
    if r.x.floor() < window.x.ceil()
        || r.y.floor() < window.y.ceil()
        || (r.x + r.w).ceil() > (window.x + window.w).floor()
        || (r.y + r.h).ceil() > (window.y + window.h).floor()
        || r.w > 4096.
        || r.h > 256.
        || (r.w.ceil() >= window.w && r.h.ceil() >= window.h)
    {
        return None;
    }
    let field = image.crop(&r)?;
    (field.width < image.width || field.height < image.height).then_some(field)
}

/// The user's language as Tesseract names it.
fn language() -> &'static str {
    highdive_core::voice_settings()
        .ok()
        .and_then(|s| highdive_core::language::find(&s.language().code))
        .map_or("eng", |l| l.tesseract)
}

/// Whether Tesseract has data to read with here: the user's language or English, downloaded by
/// Highdive or its own.
pub(crate) async fn has_language() -> bool {
    use highdive_voice::models::ocr_ready;
    tokio::task::spawn_blocking(|| ocr_ready(language()) || ocr_ready("eng"))
        .await
        .unwrap_or(false)
}

pub(crate) async fn read(field: Image) -> Option<String> {
    if field.is_blank() {
        return None;
    }
    // The user's language beside English: pinned data first, Tesseract's own as a fallback.
    let plan = tokio::task::spawn_blocking(|| highdive_voice::models::ocr_plan(language()))
        .await
        .ok()??;
    timeout(Duration::from_secs(3), recognize(field, plan))
        .await
        .ok()?
}

async fn recognize(field: Image, plan: Ocr) -> Option<String> {
    let mut command = Command::new(highdive_voice::models::tesseract());
    // No console window flashes up.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    command.args(["stdin", "stdout"]);
    if let Some(dir) = &plan.dir {
        command.arg("--tessdata-dir").arg(dir);
    }
    let mut child = command
        .args(["-l", &plan.languages, "--psm", "6"])
        .env("OMP_THREAD_LIMIT", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    #[cfg(windows)]
    highdive_core::end_with_highdive(child.raw_handle()?).ok()?;
    let mut pgm = format!("P5\n{} {}\n255\n", field.width, field.height).into_bytes();
    pgm.extend(field.bgr.as_chunks::<3>().0.iter().map(|p| {
        ((29 * u32::from(p[0]) + 150 * u32::from(p[1]) + 77 * u32::from(p[2])) >> 8) as u8
    }));
    child.stdin.take()?.write_all(&pgm).await.ok()?;
    let output = child.wait_with_output().await.ok()?;
    let text = String::from_utf8(output.stdout).ok()?.trim().to_owned();
    (output.status.success() && !text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn fixture(pgm: &[u8]) -> Image {
        let gray = pgm.strip_prefix(b"P5\n300 60\n255\n").unwrap();
        assert_eq!(gray.len(), 300 * 60);
        Image {
            width: 300,
            height: 60,
            bgr: gray.iter().flat_map(|&v| [v; 3]).collect(),
        }
    }

    const EN: &[u8] = include_bytes!("../tests/fixtures/ocr/eng.pgm");

    #[tokio::test]
    async fn a_blank_field_has_no_value() {
        let mut blank = fixture(EN);
        blank.bgr.fill(255);
        assert_eq!(read(blank).await, None);
    }

    #[test]
    fn only_the_field_reaches_ocr() {
        let image = fixture(EN);
        let logical = coords::Rect::new(-100., 10., 150., 30.);
        let window = Rect {
            x: -100,
            y: 10,
            width: 150,
            height: 30,
        };
        let field = Rect {
            x: -90,
            y: 12,
            width: 120,
            height: 25,
        };
        let get = |area| crop(&image, area, logical, window);
        let pixels = Region {
            x: 20.,
            y: 4.,
            w: 240.,
            h: 50.,
        };
        let cropped = get(Area::Element(field)).unwrap();
        assert_eq!((cropped.width, cropped.height), (240, 50));
        assert_eq!(get(Area::Pixels(pixels)), Some(cropped));
        assert_eq!(get(Area::Element(window)), None);
        assert_eq!(get(Area::Element(Rect { x: -101, ..field })), None);
        assert_eq!(get(Area::Pixels(Region { w: 400., ..pixels })), None);
        assert_eq!(get(Area::Focused), None);
    }

    #[tokio::test]
    #[ignore = "requires tesseract and highdive setup ocr download"]
    async fn recognizes_english_fields() {
        for (pgm, expected) in [
            (EN, "Hello world"),
            (
                include_bytes!("../tests/fixtures/ocr/time.pgm"),
                "Meeting at 10:30",
            ),
            (
                include_bytes!("../tests/fixtures/ocr/search.pgm"),
                "Search notes",
            ),
        ] {
            for _ in 0..5 {
                let field = fixture(pgm);
                let start = Instant::now();
                let result = read(field).await;
                eprintln!("{expected}: {:?}", start.elapsed());
                assert_eq!(result.as_deref(), Some(expected));
            }
        }
    }
}
