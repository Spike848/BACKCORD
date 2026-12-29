//! A PDF of drawn pages: each a picture as wide as an A4 sheet, compressed
//! without loss as it comes, so a long file never holds its pages' pixels at
//! once. What's written on them is drawn, not text to select.

use std::{fmt::Write as _, io::Write as _};

/// An A4 sheet's width, in points.
const WIDTH: f32 = 595.28;

/// The document as its pages are added.
pub struct PagePdf {
    bytes: Vec<u8>,
    /// Where each object after the first two starts, in their order.
    starts: Vec<usize>,
}

impl Default for PagePdf {
    fn default() -> Self {
        Self {
            // The comment's four high bytes say it's a binary file.
            bytes: b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec(),
            starts: Vec::new(),
        }
    }
}

impl PagePdf {
    /// Writes an object, a `dictionary` and maybe its stream; the first is
    /// the third of the file, after the catalogue and the pages' list.
    fn object(&mut self, dictionary: &str, stream: Option<&[u8]>) {
        self.starts.push(self.bytes.len());
        let number = self.starts.len() + 2;
        self.bytes
            .extend(format!("{number} 0 obj\n{dictionary}\n").bytes());
        if let Some(stream) = stream {
            self.bytes.extend(b"stream\n");
            self.bytes.extend(stream);
            self.bytes.extend(b"\nendstream\n");
        }
        self.bytes.extend(b"endobj\n");
    }

    /// Adds `page`, a sheet as tall as its picture's shape makes it.
    pub fn page(&mut self, page: &image::RgbImage) -> std::io::Result<()> {
        let (width, height) = page.dimensions();
        let tall = WIDTH * height as f32 / width.max(1) as f32;
        let mut packed =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        packed.write_all(page.as_raw())?;
        let packed = packed.finish()?;
        // Its three objects: the sheet, what's drawn on it, the picture.
        let first = self.starts.len() + 3;
        let (drawn, picture) = (first + 1, first + 2);
        self.object(
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {WIDTH:.2} {tall:.2}] \
                 /Contents {drawn} 0 R /Resources << /XObject << /P {picture} 0 R >> >> >>"
            ),
            None,
        );
        let content = format!("q {WIDTH:.2} 0 0 {tall:.2} 0 0 cm /P Do Q");
        self.object(
            &format!("<< /Length {} >>", content.len()),
            Some(content.as_bytes()),
        );
        self.object(
            &format!(
                "<< /Type /XObject /Subtype /Image /Width {width} /Height {height} \
                 /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode \
                 /Length {} >>",
                packed.len()
            ),
            Some(&packed),
        );
        Ok(())
    }

    /// The whole file.
    pub fn finish(mut self) -> Vec<u8> {
        let pages = self.starts.len() / 3;
        let kids: Vec<String> = (0..pages)
            .map(|page| format!("{} 0 R", page * 3 + 3))
            .collect();
        let catalogue = self.bytes.len();
        self.bytes
            .extend(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        let list = self.bytes.len();
        self.bytes.extend(
            format!(
                "2 0 obj\n<< /Type /Pages /Count {pages} /Kids [{}] >>\nendobj\n",
                kids.join(" ")
            )
            .bytes(),
        );
        let table = self.bytes.len();
        let count = self.starts.len() + 3;
        let mut end = format!("xref\n0 {count}\n0000000000 65535 f \n");
        for start in [catalogue, list].iter().chain(&self.starts) {
            let _ = writeln!(end, "{start:010} 00000 n ");
        }
        let _ = writeln!(
            end,
            "trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF"
        );
        self.bytes.extend(end.bytes());
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PDF Preview's reader opens it: every page, in order and upright.
    #[test]
    fn its_pages_read_back() {
        let mut pdf = PagePdf::default();
        for ink in [[200, 30, 30], [30, 30, 200]] {
            let mut page = image::RgbImage::from_pixel(200, 100, image::Rgb([255; 3]));
            for (_, y, pixel) in page.enumerate_pixels_mut() {
                if y < 50 {
                    *pixel = image::Rgb(ink);
                }
            }
            pdf.page(&page).unwrap();
        }
        let (pages, count) = crate::chat::pdf_pages(pdf.finish()).expect("it reads");
        assert_eq!((pages.len(), count), (2, 2));
        for (page, strong) in pages.iter().zip([0, 2]) {
            let at = |x: u32, y: u32| ((y * page.width + x) * 4) as usize;
            let top = at(page.width / 2, page.height / 4);
            assert!(page.rgba[top + strong] > 150);
            assert!(page.rgba[top + 1] < 80, "its colour, at the top");
            let bottom = at(page.width / 2, page.height * 3 / 4);
            assert!(page.rgba[bottom + 1] > 240, "white, at the bottom");
        }
    }
}
