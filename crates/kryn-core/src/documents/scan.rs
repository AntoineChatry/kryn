//! Text of the pages that are images, recognised by Windows itself: nothing leaves the computer.
//! The languages are those of the user that have it installed.

use windows::core::{Result, HRESULT, HSTRING};
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::BitmapDecoder;
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::ERROR_WRONG_PASSWORD;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

/// Of the longest side of a page, in pixels: about 200 dots per inch for A4.
const SIDE: f32 = 2400.0;

/// Of a wrong or missing password.
pub const PASSWORD: HRESULT = HRESULT::from_win32(ERROR_WRONG_PASSWORD.0);

pub struct Reader {
    doc: PdfDocument,
    engine: OcrEngine,
}

impl Reader {
    pub fn open(bytes: &[u8], password: &str) -> Result<Self> {
        Self::of(load(bytes, password)?)
    }

    /// Fails when Windows has no recognition for the languages of the user.
    pub fn of(doc: PdfDocument) -> Result<Self> {
        Ok(Self { doc, engine: OcrEngine::TryCreateFromUserProfileLanguages()? })
    }

    pub fn pages(&self) -> Result<u32> {
        self.doc.PageCount()
    }

    /// `number`: from 1.
    pub fn page(&self, number: u32) -> Result<String> {
        let page = self.doc.GetPage(number.saturating_sub(1))?;
        let size = page.Size()?;
        let side = SIDE.min(OcrEngine::MaxImageDimension()? as f32);
        let scale = side / size.Width.max(size.Height).max(1.0);
        let options = PdfPageRenderOptions::new()?;
        options.SetDestinationWidth((size.Width * scale).max(1.0) as u32)?;
        options.SetDestinationHeight((size.Height * scale).max(1.0) as u32)?;
        let image = InMemoryRandomAccessStream::new()?;
        page.RenderWithOptionsToStreamAsync(&image, &options)?.join()?;
        image.Seek(0)?;
        let bitmap = BitmapDecoder::CreateAsync(&image)?.join()?.GetSoftwareBitmapAsync()?.join()?;
        let mut text = String::new();
        for line in self.engine.RecognizeAsync(&bitmap)?.join()?.Lines()? {
            text.push_str(&line.Text()?.to_string_lossy());
            text.push('\n');
        }
        Ok(text)
    }
}

pub fn load(bytes: &[u8], password: &str) -> Result<PdfDocument> {
    // SAFETY: no conditions. Already done on this thread in another way: it can be used all the same.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    if password.is_empty() {
        PdfDocument::LoadFromStreamAsync(&stream)?.join()
    } else {
        PdfDocument::LoadFromStreamWithPasswordAsync(&stream, &HSTRING::from(password))?.join()
    }
}
