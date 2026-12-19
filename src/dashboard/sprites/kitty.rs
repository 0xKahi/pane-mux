//! Lazy GIF compositing and Kitty graphics protocol helpers.

use std::{collections::HashMap, io::Write};

use anyhow::{Context, Result, ensure};
use gif::{ColorOutput, DecodeOptions, DisposalMethod};
use ratatui::{buffer::Buffer, layout::Rect, style::Color};

use super::catalog::SpriteVariant;

pub const DELETE_ALL_SEQ: &str = "\x1b_Ga=d,d=a,q=2\x1b\\\x1b_Ga=d,d=A,q=2\x1b\\";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaFrame {
    pub width: u16,
    pub height: u16,
    pub pixels: Vec<u8>,
    pub delay_ms: u32,
}

/// Decode and composite each frame onto a transparent logical-screen canvas.
pub fn decode_gif(bytes: &[u8]) -> Result<Vec<RgbaFrame>> {
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::RGBA);
    let mut decoder = options.read_info(bytes).context("reading sprite GIF")?;
    let (width, height) = (decoder.width(), decoder.height());
    let mut canvas = vec![0; usize::from(width) * usize::from(height) * 4];
    let mut frames = Vec::new();
    while let Some(frame) = decoder.read_next_frame().context("decoding sprite frame")? {
        let previous = (frame.dispose == DisposalMethod::Previous).then(|| canvas.clone());
        for y in 0..usize::from(frame.height) {
            for x in 0..usize::from(frame.width) {
                let (cx, cy) = (usize::from(frame.left) + x, usize::from(frame.top) + y);
                if cx >= usize::from(width) || cy >= usize::from(height) {
                    continue;
                }
                let source = (y * usize::from(frame.width) + x) * 4;
                let target = (cy * usize::from(width) + cx) * 4;
                if frame.buffer[source + 3] != 0 {
                    canvas[target..target + 4].copy_from_slice(&frame.buffer[source..source + 4]);
                }
            }
        }
        let delay = u32::from(frame.delay) * 10;
        frames.push(RgbaFrame {
            width,
            height,
            pixels: canvas.clone(),
            delay_ms: if delay < 20 { 100 } else { delay },
        });
        match frame.dispose {
            DisposalMethod::Previous => canvas = previous.expect("saved previous canvas"),
            DisposalMethod::Background => {
                for y in usize::from(frame.top)
                    ..(usize::from(frame.top) + usize::from(frame.height)).min(usize::from(height))
                {
                    let left = usize::from(frame.left).min(usize::from(width));
                    let right = (usize::from(frame.left) + usize::from(frame.width))
                        .min(usize::from(width));
                    let start = (y * usize::from(width) + left) * 4;
                    let end = (y * usize::from(width) + right) * 4;
                    canvas[start..end].fill(0);
                }
            }
            DisposalMethod::Any | DisposalMethod::Keep => {}
        }
    }
    ensure!(!frames.is_empty(), "sprite GIF has no frames");
    Ok(frames)
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = chunk.get(1).copied().unwrap_or(0);
        let c = chunk.get(2).copied().unwrap_or(0);
        output.push(TABLE[usize::from(a >> 2)] as char);
        output.push(TABLE[usize::from(((a & 3) << 4) | (b >> 4))] as char);
        output.push(if chunk.len() > 1 {
            TABLE[usize::from(((b & 15) << 2) | (c >> 6))] as char
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            TABLE[usize::from(c & 63)] as char
        } else {
            '='
        });
    }
    output
}

pub fn encode_upload_sequences(
    image_id: u32,
    frames: &[RgbaFrame],
    cols: u16,
    rows: u16,
) -> Vec<String> {
    let mut sequences = Vec::new();
    for (index, frame) in frames.iter().enumerate() {
        let payload = base64_encode(&frame.pixels);
        let header = if index == 0 {
            format!(
                "a=t,f=32,s={},v={},i={image_id},q=2",
                frame.width, frame.height
            )
        } else {
            format!(
                "a=f,f=32,s={},v={},i={image_id},z={},q=2",
                frame.width, frame.height, frame.delay_ms
            )
        };
        let chunks = payload.as_bytes().chunks(4096);
        let count = chunks.len();
        for (chunk_index, chunk) in chunks.enumerate() {
            let more = u8::from(chunk_index + 1 < count);
            let parameters = if chunk_index == 0 {
                format!("{header},m={more}")
            } else if index > 0 {
                format!("a=f,m={more}")
            } else {
                format!("m={more}")
            };
            // Base64 is always ASCII.
            sequences.push(format!(
                "\x1b_G{parameters};{}\x1b\\",
                std::str::from_utf8(chunk).expect("base64 ASCII")
            ));
        }
    }
    if frames.len() > 1 {
        sequences.push(format!(
            "\x1b_Ga=a,i={image_id},r=1,z={},q=2;\x1b\\",
            frames[0].delay_ms
        ));
        sequences.push(format!("\x1b_Ga=a,i={image_id},s=3,v=1,q=2;\x1b\\"));
    }
    if !frames.is_empty() {
        sequences.push(format!(
            "\x1b_Ga=p,U=1,i={image_id},c={cols},r={rows},q=2;\x1b\\"
        ));
    }
    sequences
}

// First sixteen entries of Kitty's official row/column diacritic table.
const DIACRITICS: [char; 16] = [
    '\u{0305}', '\u{030d}', '\u{030e}', '\u{0310}', '\u{0312}', '\u{033d}', '\u{033e}', '\u{033f}',
    '\u{0346}', '\u{034a}', '\u{034b}', '\u{034c}', '\u{0350}', '\u{0351}', '\u{0352}', '\u{0357}',
];

/// Coordinates must be within the supported 16-by-16 placeholder table.
pub fn placeholder_cell(image_id: u32, row: u16, col: u16) -> (String, Color) {
    let text = format!(
        "\u{10eeee}{}{}",
        DIACRITICS[usize::from(row)],
        DIACRITICS[usize::from(col)]
    );
    let color = Color::Rgb(
        (image_id >> 16) as u8,
        (image_id >> 8) as u8,
        image_id as u8,
    );
    (text, color)
}

#[derive(Default)]
pub struct KittySpriteBank {
    image_ids: HashMap<&'static str, u32>,
    next_image_id: u32,
}

impl KittySpriteBank {
    pub fn new() -> Self {
        Self::default()
    }

    /// Upload only on first use. Cache only after all bytes have been written.
    pub fn ensure_uploaded(
        &mut self,
        variant: &'static SpriteVariant,
        writer: &mut dyn Write,
    ) -> Result<u32> {
        if let Some(&id) = self.image_ids.get(variant.id) {
            return Ok(id);
        }
        let id = self.next_image_id.max(1);
        ensure!(id <= 0xff_ffff, "Kitty image IDs exhausted");
        let frames = decode_gif(variant.bytes)?;
        let pending = encode_upload_sequences(id, &frames, 4, 2).concat();
        writer
            .write_all(pending.as_bytes())
            .context("uploading Kitty sprite")?;
        self.next_image_id = id + 1;
        self.image_ids.insert(variant.id, id);
        Ok(id)
    }

    pub fn render_placeholder(buf: &mut Buffer, area: Rect, image_id: u32) {
        let visible = area.intersection(buf.area);
        for y in visible.y..visible.bottom().min(area.y.saturating_add(2)) {
            for x in visible.x..visible.right().min(area.x.saturating_add(4)) {
                let (text, color) = placeholder_cell(image_id, y - area.y, x - area.x);
                buf[(x, y)].reset();
                buf[(x, y)].set_symbol(&text).set_fg(color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::sprites::catalog::all_variants;

    #[test]
    fn real_gif_decodes_and_uploads_once() {
        let variant = &all_variants()[0];
        let frames = decode_gif(variant.bytes).unwrap();
        assert!(frames.len() > 1);
        assert!(frames.iter().all(|f| f.pixels.len()
            == usize::from(f.width) * usize::from(f.height) * 4
            && f.delay_ms >= 20));
        let mut bank = KittySpriteBank::new();
        let mut output = Vec::new();
        assert_eq!(bank.ensure_uploaded(variant, &mut output).unwrap(), 1);
        let len = output.len();
        assert_eq!(bank.ensure_uploaded(variant, &mut output).unwrap(), 1);
        assert_eq!(output.len(), len);
        let output = String::from_utf8(output).unwrap();
        for expected in [
            "a=t",
            "a=f",
            "a=a,i=1,s=3,v=1",
            "a=p,U=1,i=1,c=4,r=2",
            "a=a,i=1,r=1,z=",
        ] {
            assert!(output.contains(expected), "missing {expected}");
        }
    }

    #[test]
    fn compositing_honors_offsets_transparency_and_disposal() {
        let mut bytes = Vec::new();
        {
            let palette = [0, 0, 0, 255, 0, 0, 0, 255, 0];
            let mut encoder = gif::Encoder::new(&mut bytes, 2, 1, &palette).unwrap();
            for (left, pixels, dispose, delay) in [
                (0, vec![1, 1], DisposalMethod::Keep, 0),
                (1, vec![2], DisposalMethod::Previous, 1),
                (0, vec![0], DisposalMethod::Background, 2),
                (1, vec![2], DisposalMethod::Keep, 3),
            ] {
                let frame = gif::Frame {
                    left,
                    width: pixels.len() as u16,
                    height: 1,
                    buffer: pixels.into(),
                    transparent: Some(0),
                    dispose,
                    delay,
                    ..gif::Frame::default()
                };
                encoder.write_frame(&frame).unwrap();
            }
        }
        let frames = decode_gif(&bytes).unwrap();
        let red = [255, 0, 0, 255];
        let green = [0, 255, 0, 255];
        assert_eq!(frames[0].pixels, [red, red].concat());
        assert_eq!(frames[1].pixels, [red, green].concat());
        assert_eq!(frames[2].pixels, [red, red].concat());
        assert_eq!(frames[3].pixels, [[0; 4], green].concat());
        assert_eq!(
            frames.iter().map(|f| f.delay_ms).collect::<Vec<_>>(),
            [100, 100, 20, 30]
        );
    }

    #[test]
    fn protocol_helpers() {
        assert_eq!(
            DELETE_ALL_SEQ,
            "\x1b_Ga=d,d=a,q=2\x1b\\\x1b_Ga=d,d=A,q=2\x1b\\"
        );
        assert_eq!(
            placeholder_cell(0x123456, 0, 1),
            (
                "\u{10eeee}\u{0305}\u{030d}".into(),
                Color::Rgb(0x12, 0x34, 0x56)
            )
        );
        assert_eq!(placeholder_cell(1, 15, 2).0, "\u{10eeee}\u{0357}\u{030e}");
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(input.as_bytes()), expected);
        }
        let frame = RgbaFrame {
            width: 64,
            height: 32,
            pixels: vec![0; 64 * 32 * 4],
            delay_ms: 100,
        };
        let animated = encode_upload_sequences(7, &[frame.clone(), frame.clone()], 4, 2);
        let frame_start = animated
            .iter()
            .position(|s| s.starts_with("\x1b_Ga=f,f=32"))
            .unwrap();
        let continuations: Vec<_> = animated[frame_start + 1..]
            .iter()
            .take_while(|s| !s.starts_with("\x1b_Ga=a"))
            .collect();
        assert!(continuations.len() > 1);
        for sequence in &continuations[..continuations.len() - 1] {
            assert!(sequence.starts_with("\x1b_Ga=f,m=1;"));
        }
        assert!(continuations.last().unwrap().starts_with("\x1b_Ga=f,m=0;"));
        let sequences = encode_upload_sequences(7, &[frame], 4, 2);
        assert!(sequences[0].contains("m=1;"));
        assert!(sequences[sequences.len() - 2].contains("m=0;"));
        assert!(!sequences.iter().any(|s| s.contains("a=a")));
        for seq in &sequences[..sequences.len() - 1] {
            assert!(seq.split_once(';').unwrap().1.len() <= 4096 + 2);
        }
    }

    #[test]
    fn placeholder_grid_is_clipped() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 6, 4));
        KittySpriteBank::render_placeholder(&mut buffer, Rect::new(1, 1, 5, 3), 0xabcdef);
        for row in 0..2 {
            for col in 0..4 {
                assert_eq!(
                    buffer[(col + 1, row + 1)].symbol(),
                    placeholder_cell(0xabcdef, row, col).0
                );
            }
        }
        assert_eq!(buffer[(5, 1)].symbol(), " ");
        assert_eq!(buffer[(1, 3)].symbol(), " ");
    }
}
