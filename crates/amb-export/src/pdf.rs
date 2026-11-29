// SPDX-License-Identifier: GPL-3.0-or-later
//! A small PDF writer for print layouts and contact sheets: pages that hold
//! JPEG pictures (embedded as they are) and lines of text in the standard
//! Helvetica. No dependency; PDF 1.4 with a plain cross-reference table.
//!
//! Positions are in points from the page's top-left corner; the writer
//! turns them into PDF's bottom-left.

use std::fmt::Write as _;
use std::path::Path;

/// Points in a millimetre (a point is 1/72 inch).
pub const PT_PER_MM: f64 = 72.0 / 25.4;

/// One picture on a page: an RGB baseline JPEG, drawn in the box
/// `x, y, w, h` (points, from the top-left).
#[derive(Debug, Clone)]
pub struct PdfImage {
    pub jpeg: Vec<u8>,
    pub px_w: u32,
    pub px_h: u32,
    pub x_pt: f64,
    pub y_pt: f64,
    pub w_pt: f64,
    pub h_pt: f64,
}

impl PdfImage {
    /// `rgb` as a baseline JPEG of `quality` (1 to 100), to be drawn in the
    /// box `x, y, w, h` (points, from the top-left).
    pub fn from_rgb(
        rgb: &image::RgbImage,
        quality: u8,
        [x_pt, y_pt, w_pt, h_pt]: [f64; 4],
    ) -> Result<PdfImage, String> {
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, quality)
            .encode_image(rgb)
            .map_err(|e| format!("JPEG: {e}"))?;
        Ok(PdfImage {
            jpeg,
            px_w: rgb.width(),
            px_h: rgb.height(),
            x_pt,
            y_pt,
            w_pt,
            h_pt,
        })
    }
}

/// One line of text; `y_pt` is its baseline, from the top.
#[derive(Debug, Clone)]
pub struct PdfText {
    pub text: String,
    pub x_pt: f64,
    pub y_pt: f64,
    pub size_pt: f64,
}

#[derive(Debug, Clone, Default)]
pub struct PdfPage {
    pub width_pt: f64,
    pub height_pt: f64,
    pub images: Vec<PdfImage>,
    pub texts: Vec<PdfText>,
}

/// Objects before the pages: catalog, page tree, font, info.
const FIXED_OBJECTS: usize = 4;

/// The text as bytes of a PDF string in WinAnsi: Latin-1 letters stay,
/// anything else (and the controls) becomes `?`; `(`, `)` and `\` are escaped.
fn pdf_string(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 2);
    out.push(b'(');
    for c in text.chars() {
        let b = match c as u32 {
            0x20..=0x7E | 0xA0..=0xFF => c as u32 as u8,
            _ => b'?',
        };
        if matches!(b, b'(' | b')' | b'\\') {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.push(b')');
    out
}

/// The drawing commands of one page.
fn content(page: &PdfPage) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, im) in page.images.iter().enumerate() {
        let y = page.height_pt - im.y_pt - im.h_pt;
        let _ = writeln!(
            out_str(&mut out),
            "q {:.3} 0 0 {:.3} {:.3} {:.3} cm /Im{} Do Q",
            im.w_pt,
            im.h_pt,
            im.x_pt,
            y,
            i
        );
    }
    for t in &page.texts {
        let _ = write!(
            out_str(&mut out),
            "BT /F1 {:.2} Tf {:.3} {:.3} Td ",
            t.size_pt,
            t.x_pt,
            page.height_pt - t.y_pt
        );
        out.extend(pdf_string(&t.text));
        out.extend(b" Tj ET\n");
    }
    out
}

/// A `fmt::Write` view of a byte buffer, for the numbers.
struct Bytes<'a>(&'a mut Vec<u8>);

impl std::fmt::Write for Bytes<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend(s.as_bytes());
        Ok(())
    }
}

fn out_str(v: &mut Vec<u8>) -> Bytes<'_> {
    Bytes(v)
}

/// The whole file for `pages`.
fn build(pages: &[PdfPage]) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::new();
    let mut object = |out: &mut Vec<u8>, body: &[u8]| {
        offsets.push(out.len());
        let n = offsets.len();
        out.extend(format!("{n} 0 obj\n").as_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    };
    // Object numbers: a page's own objects follow each other (page,
    // content, then its images), so they can be worked out ahead.
    let mut next = FIXED_OBJECTS + 1;
    let mut first = Vec::new();
    for p in pages {
        first.push(next);
        next += 2 + p.images.len();
    }
    let kids: Vec<String> = first.iter().map(|n| format!("{n} 0 R")).collect();
    object(&mut out, b"<< /Type /Catalog /Pages 2 0 R >>");
    object(
        &mut out,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        )
        .as_bytes(),
    );
    object(
        &mut out,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    object(&mut out, b"<< /Producer (Ambrotype) >>");
    for (p, &n) in pages.iter().zip(&first) {
        let xobjects: Vec<String> = (0..p.images.len())
            .map(|i| format!("/Im{i} {} 0 R", n + 2 + i))
            .collect();
        object(
            &mut out,
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] \
                 /Resources << /Font << /F1 3 0 R >> /XObject << {} >> >> /Contents {} 0 R >>",
                p.width_pt,
                p.height_pt,
                xobjects.join(" "),
                n + 1
            )
            .as_bytes(),
        );
        let c = content(p);
        let mut body = format!("<< /Length {} >>\nstream\n", c.len()).into_bytes();
        body.extend(c);
        body.extend(b"\nendstream");
        object(&mut out, &body);
        for im in &p.images {
            let mut body = format!(
                "<< /Type /XObject /Subtype /Image /Width {} /Height {} \
                 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
                im.px_w,
                im.px_h,
                im.jpeg.len()
            )
            .into_bytes();
            body.extend(&im.jpeg);
            body.extend(b"\nendstream");
            object(&mut out, &body);
        }
    }
    let xref = out.len();
    let mut table = format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for o in &offsets {
        let _ = writeln!(table, "{o:010} 00000 n ");
    }
    let _ = write!(
        table,
        "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        offsets.len() + 1
    );
    out.extend(table.as_bytes());
    out
}

/// Write `pages` to `out`, whole or not at all: to a temporary file beside
/// it first, then renamed over it.
pub fn write_pdf(pages: &[PdfPage], out: &Path) -> Result<(), String> {
    if pages.is_empty() {
        return Err("a PDF needs at least one page".into());
    }
    let bytes = build(pages);
    let name = out
        .file_name()
        .ok_or_else(|| format!("{}: not a file path", out.display()))?;
    let tmp = out.with_file_name(format!(
        ".{}.amb-tmp-{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::rename(&tmp, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", out.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_pixel(8, 6, image::Rgb([200, 30, 30]));
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90)
            .encode_image(&img)
            .unwrap();
        bytes
    }

    fn page(w: f64, h: f64) -> PdfPage {
        PdfPage {
            width_pt: w,
            height_pt: h,
            images: vec![PdfImage {
                jpeg: jpeg(),
                px_w: 8,
                px_h: 6,
                x_pt: 10.0,
                y_pt: 20.0,
                w_pt: 80.0,
                h_pt: 60.0,
            }],
            texts: vec![PdfText {
                text: "IMG (1) \\ é ☺".into(),
                x_pt: 10.0,
                y_pt: 100.0,
                size_pt: 8.0,
            }],
        }
    }

    fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    #[test]
    fn two_pages_with_a_correct_xref() {
        let bytes = build(&[page(200.0, 300.0), page(300.0, 200.0)]);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        let start = find(&bytes, b"startxref\n").unwrap() + "startxref\n".len();
        let end = start + bytes[start..].iter().position(|&b| b == b'\n').unwrap();
        let xref: usize = std::str::from_utf8(&bytes[start..end])
            .unwrap()
            .parse()
            .unwrap();
        assert!(bytes[xref..].starts_with(b"xref\n0 "));
        let text = String::from_utf8_lossy(&bytes[xref..]).into_owned();
        let mut lines = text.lines().skip(1);
        let count: usize = lines
            .next()
            .unwrap()
            .trim_start_matches("0 ")
            .parse()
            .unwrap();
        // 4 fixed objects, then 3 per page (page, content, one image).
        assert_eq!(count, 1 + FIXED_OBJECTS + 6);
        lines.next(); // the free entry
        for n in 1..count {
            let off: usize = lines.next().unwrap()[..10].parse().unwrap();
            let want = format!("{n} 0 obj\n");
            assert!(bytes[off..].starts_with(want.as_bytes()), "object {n}");
        }
        assert!(String::from_utf8_lossy(&bytes).contains("/Count 2"));
        assert!(String::from_utf8_lossy(&bytes).contains("/Producer (Ambrotype)"));
        assert!(find(&bytes, b"/Filter /DCTDecode").is_some());
    }

    #[test]
    fn text_is_escaped_and_latin1() {
        assert_eq!(pdf_string("a(b)c\\"), b"(a\\(b\\)c\\\\)".to_vec());
        assert_eq!(pdf_string("é☺\n"), b"(\xE9??)".to_vec());
    }

    #[test]
    fn y_runs_from_the_top() {
        let c = String::from_utf8_lossy(&content(&page(200.0, 300.0))).into_owned();
        // The picture's bottom edge: 300 - 20 - 60 = 220; the baseline: 200.
        assert!(
            c.contains("80.000 0 0 60.000 10.000 220.000 cm /Im0 Do"),
            "{c}"
        );
        assert!(c.contains("10.000 200.000 Td"), "{c}");
    }

    #[test]
    fn written_whole_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("amb-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("x.pdf");
        write_pdf(&[page(200.0, 300.0)], &out).unwrap();
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF-1.4"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        assert!(write_pdf(&[], &out).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
