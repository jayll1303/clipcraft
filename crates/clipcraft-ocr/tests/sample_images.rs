//! Reads real pictures of text. They were drawn with Segoe UI at 14 pixels, as
//! in a screenshot, from made-up text.

use std::io::Cursor;

use clipcraft_ocr::{MAX_PIXELS, OcrError, read_text};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

const LIGHT: &[u8] = include_bytes!("images/vietnamese-light.png");
const DARK: &[u8] = include_bytes!("images/vietnamese-dark.png");

fn assert_reads(png: &[u8], phrases: &[&str]) {
    let text = read_text(png).unwrap();
    for phrase in phrases {
        assert!(text.contains(phrase), "{phrase:?} is not in:\n{text}");
    }
}

fn png(image: RgbaImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(image).write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

#[test]
fn reads_vietnamese_with_its_marks() {
    assert_reads(LIGHT, &[
        "Hoá đơn điện tử",
        "Tổng cộng phải trả: 1.250.000 đồng",
        "Vui lòng chuyển khoản trước ngày thứ sáu",
        "Nguyễn Thị Hồng Phượng",
        "đường Trần Hưng Đạo, quận Hoàn Kiếm",
        "Mật khẩu mạng không được chia sẻ cho khách",
    ]);
}

#[test]
fn reads_light_text_on_dark() {
    assert_reads(DARK, &["Tổng cộng phải trả", "chuyển khoản", "Nguyễn Thị Hồng Phượng"]);
}

#[test]
fn reads_english_too() {
    assert_reads(LIGHT, &["export the logo before Friday"]);
}

#[test]
fn reads_text_on_a_transparent_background() {
    let mut image = image::load_from_memory(LIGHT).unwrap().to_rgba8();
    for pixel in image.pixels_mut() {
        let dark = 255 - pixel.0[1];
        *pixel = Rgba([0, 0, 0, dark]);
    }
    assert_reads(&png(image), &["Tổng cộng phải trả", "export the logo"]);
}

#[test]
fn a_picture_without_text_has_none() {
    assert_eq!(read_text(&png(RgbaImage::from_pixel(300, 200, Rgba([90, 140, 200, 255])))).unwrap(), "");
    assert_eq!(read_text(&png(RgbaImage::from_pixel(1, 1, Rgba([0, 0, 0, 255])))).unwrap(), "");
}

#[test]
fn a_huge_picture_is_refused_before_it_is_loaded() {
    let mut huge = png(RgbaImage::new(1, 1));
    // Only the header says so: width and height follow "IHDR".
    let (width, height) = (8192_u32, 8192_u32);
    assert!(u64::from(width) * u64::from(height) > MAX_PIXELS);
    huge[16..20].copy_from_slice(&width.to_be_bytes());
    huge[20..24].copy_from_slice(&height.to_be_bytes());
    let checksum = crc32(&huge[12..29]);
    huge[29..33].copy_from_slice(&checksum.to_be_bytes());
    assert!(matches!(read_text(&huge), Err(OcrError::TooLarge)));
}

/// The checksum of a PNG chunk.
fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(u32::MAX, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 })
    })
}

#[test]
fn a_file_that_is_no_picture_is_an_error() {
    assert!(read_text(b"not a picture").is_err());
}
