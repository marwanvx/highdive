//! Set-of-marks: numbered boxes drawn on the model's copy of the frame, never on the raw one.

/// Element box in model-frame pixels, already clipped to the frame.
pub(super) struct Mark {
    pub id: u32,
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

const RED: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255, 255, 255];
/// 3x5 digits, one row per byte, bit 2 is the left column.
const FONT: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 2, 2, 2],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

/// `sent` is the width the model gets the frame at: labels are larger on one that is shrunk.
pub(super) fn draw(bgr: &mut [u8], width: usize, sent: usize, marks: &[Mark]) {
    let height = bgr.len() / 3 / width;
    let scale = 2 * width.div_ceil(sent);
    let mut put = |x: usize, y: usize, color: [u8; 3]| {
        if x < width && y < height {
            bgr[(y * width + x) * 3..][..3].copy_from_slice(&color);
        }
    };
    for m in marks {
        for x in m.left..m.right {
            put(x, m.top, RED);
            put(x, m.bottom - 1, RED);
        }
        for y in m.top..m.bottom {
            put(m.left, y, RED);
            put(m.right - 1, y, RED);
        }
        let digits: Vec<usize> =
            m.id.to_string()
                .bytes()
                .map(|b| usize::from(b - b'0'))
                .collect();
        let (label_w, label_h) = ((digits.len() * 4 + 1) * scale, 7 * scale);
        // Top-left corner; a box smaller than its label spills over, and the number stays legible.
        let (x0, y0) = (m.left, m.top);
        for y in y0..y0 + label_h {
            for x in x0..x0 + label_w {
                put(x, y, RED);
            }
        }
        for (i, d) in digits.iter().enumerate() {
            for (row, bits) in FONT[*d].iter().enumerate() {
                for col in 0..3 {
                    if bits >> (2 - col) & 1 == 1 {
                        for (dx, dy) in (0..scale).flat_map(|a| (0..scale).map(move |b| (a, b))) {
                            put(
                                x0 + (i * 4 + 1 + col) * scale + dx,
                                y0 + (1 + row) * scale + dy,
                                WHITE,
                            );
                        }
                    }
                }
            }
        }
    }
}
