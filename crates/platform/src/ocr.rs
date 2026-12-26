//! Reads the words in a picture with what Windows brings along. Nothing leaves the computer.
use windows::core::*;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::{FileAccessMode, StorageFile};

/// One line of text for each line in the picture; empty if there are none. Takes a while.
pub fn read(path: &str) -> Result<String> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
    let picture = BitmapDecoder::CreateAsync(&stream)?.join()?.GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?.join()?;
    // Fails when none of the user's languages has the part that reads.
    let found = OcrEngine::TryCreateFromUserProfileLanguages()?.RecognizeAsync(&picture)?.join()?;
    Ok(found.Lines()?.into_iter().filter_map(|l| l.Text().ok()).map(|t| t.to_string()).collect::<Vec<_>>().join("\r\n"))
}
