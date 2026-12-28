//! Reads the text in an image with Tesseract, which is built into the program
//! together with its Vietnamese model. That model reads English too. Nothing is
//! loaded from disk or sent over the network.

use image::ImageFormat;
use tesseract_rs::{TesseractAPI, TesseractError};

/// `vie.traineddata` of <https://github.com/tesseract-ocr/tessdata_fast>.
const MODEL: &[u8] = include_bytes!("../data/vie.traineddata");
const LANGUAGE: &str = "vie";
/// Tesseract's number for its neural network, the only engine the model has.
const NEURAL_NETWORK: i32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum OcrError {
    #[error("image: {0}")]
    Image(#[from] image::ImageError),
    #[error("text recognition: {0}")]
    Tesseract(#[from] TesseractError),
    #[error("the image is too large")]
    TooLarge,
}

/// The text in a PNG, line by line; empty if there is none. Takes from a tenth
/// of a second to several seconds, on the calling thread only.
pub fn read_text(png: &[u8]) -> Result<String, OcrError> {
    let image = image::load_from_memory_with_format(png, ImageFormat::Png)?.to_rgba8();
    let size = |pixels: u32| i32::try_from(pixels).map_err(|_| OcrError::TooLarge);
    let (width, height) = (size(image.width())?, size(image.height())?);
    let gray: Vec<u8> = image.pixels().map(|pixel| gray_on_white(pixel.0)).collect();
    drop(image);
    let model_size = i32::try_from(MODEL.len()).map_err(|_| OcrError::TooLarge)?;
    let tesseract = TesseractAPI::new();
    tesseract.init_5(MODEL, model_size, LANGUAGE, NEURAL_NETWORK, &[])?;
    tesseract.set_image(&gray, width, height, 1, width)?;
    Ok(tesseract.get_utf8_text()?.trim().to_owned())
}

/// How bright a pixel looks on white paper. Without its alpha, a transparent
/// background may count as black and hide black text.
fn gray_on_white([red, green, blue, alpha]: [u8; 4]) -> u8 {
    let [red, green, blue, alpha] = [red, green, blue, alpha].map(u32::from);
    let gray = (299 * red + 587 * green + 114 * blue) / 1000;
    u8::try_from((gray * alpha + 255 * (255 - alpha)) / 255).unwrap_or(u8::MAX)
}

#[cfg(test)]
mod tests {
    use super::gray_on_white;

    #[test]
    fn transparent_pixels_are_white() {
        assert_eq!(gray_on_white([0, 0, 0, 0]), 255);
        assert_eq!(gray_on_white([0, 0, 0, 255]), 0);
        assert_eq!(gray_on_white([255, 255, 255, 255]), 255);
        assert_eq!(gray_on_white([0, 0, 0, 128]), 127);
    }
}
