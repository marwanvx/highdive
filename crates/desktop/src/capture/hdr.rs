//! HDR screens hand out linear light in half floats (scRGB, where 1.0 is 80 nits); models get sRGB bytes. Here so
//! every system tests it.

fn half(bits: u16) -> f32 {
    let sign = if bits >> 15 == 1 { -1.0 } else { 1.0 };
    let (exponent, fraction) = (i32::from(bits >> 10 & 31), f32::from(bits & 1023));
    sign * match exponent {
        0 => fraction * 2f32.powi(-24),
        31 => f32::INFINITY,
        _ => (1.0 + fraction / 1024.0) * 2f32.powi(exponent - 15),
    }
}

/// The sRGB byte for every half float, with `white` (in scRGB units) becoming 255. Brighter is clipped.
pub fn srgb_table(white: f32) -> Box<[u8]> {
    (0..=u16::MAX)
        .map(|bits| {
            let linear = (half(bits) / white.max(1.0)).clamp(0.0, 1.0);
            let encoded = if linear <= 0.003_130_8 {
                linear * 12.92
            } else {
                1.055 * linear.powf(1.0 / 2.4) - 0.055
            };
            (encoded * 255.0).round() as u8
        })
        .collect()
}

/// One row of RGBA half floats into BGRx bytes.
pub fn row(table: &[u8], from: &[u8], to: &mut [u8]) {
    for (to, from) in to
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(from.as_chunks::<8>().0)
    {
        let channel =
            |i: usize| table[usize::from(u16::from_le_bytes([from[2 * i], from[2 * i + 1]]))];
        *to = [channel(2), channel(1), channel(0), 255];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_stays_white_and_greys_keep_their_bytes() {
        // Half floats of 0, 0.5, 1, 2.5 and -1.
        let [black, mid, one, bright, negative] = [0x0000, 0x3800, 0x3C00, 0x4100, 0xBC00];
        let table = srgb_table(1.0);
        assert_eq!(
            [black, mid, one, bright, negative].map(|h: u16| table[usize::from(h)]),
            [0, 188, 255, 255, 0]
        );
        // With the system's white at 200 nits, what is 2.5 is white and 1.0 is a grey, not clipped.
        let table = srgb_table(2.5);
        assert_eq!(table[usize::from(bright as u16)], 255);
        assert_eq!(table[usize::from(one as u16)], 170);
        let mut bgrx = [0; 4];
        let rgba: Vec<u8> = [one, mid, black, one]
            .iter()
            .flat_map(|h: &u16| h.to_le_bytes())
            .collect();
        row(&srgb_table(1.0), &rgba, &mut bgrx);
        assert_eq!(bgrx, [0, 188, 255, 255]);
    }
}
