//! Embedded Nano Banana 3D soft-glass file-type icon family (64×64 RGBA PNGs).
//! Decoded once lazily via WIC into `smooth_compose::Bitmap` instances so Smooth stays a single EXE.
use smooth_compose::Bitmap;
use smooth_core::explorer::EntryKind;
use smooth_platform::image::decode;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

struct RawSet {
    folder: &'static [u8],
    drive: &'static [u8],
    image: &'static [u8],
    video: &'static [u8],
    audio: &'static [u8],
    pdf: &'static [u8],
    doc: &'static [u8],
    sheet: &'static [u8],
    slides: &'static [u8],
    archive: &'static [u8],
    text: &'static [u8],
    code: &'static [u8],
    exe: &'static [u8],
    unknown: &'static [u8],
}

const RAW: RawSet = RawSet {
    folder: include_bytes!("../res/file_icons/folder.png"),
    drive: include_bytes!("../res/file_icons/drive.png"),
    image: include_bytes!("../res/file_icons/image.png"),
    video: include_bytes!("../res/file_icons/video.png"),
    audio: include_bytes!("../res/file_icons/audio.png"),
    pdf: include_bytes!("../res/file_icons/pdf.png"),
    doc: include_bytes!("../res/file_icons/doc.png"),
    sheet: include_bytes!("../res/file_icons/sheet.png"),
    slides: include_bytes!("../res/file_icons/slides.png"),
    archive: include_bytes!("../res/file_icons/archive.png"),
    text: include_bytes!("../res/file_icons/text.png"),
    code: include_bytes!("../res/file_icons/code.png"),
    exe: include_bytes!("../res/file_icons/exe.png"),
    unknown: include_bytes!("../res/file_icons/unknown.png"),
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileIcon {
    Folder,
    Drive,
    Image,
    Video,
    Audio,
    Pdf,
    Doc,
    Sheet,
    Slides,
    Archive,
    Text,
    Code,
    Exe,
    Unknown,
}

impl FileIcon {
    pub fn of(ext: &str, kind: EntryKind) -> Self {
        if kind == EntryKind::Folder {
            return FileIcon::Folder;
        }
        match ext.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "avif" | "tif" | "tiff" | "jfif" => FileIcon::Image,
            "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "m4v" => FileIcon::Video,
            "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac" | "wma" | "opus" => FileIcon::Audio,
            "pdf" => FileIcon::Pdf,
            "doc" | "docx" | "odt" | "rtf" => FileIcon::Doc,
            "xls" | "xlsx" | "csv" | "ods" => FileIcon::Sheet,
            "ppt" | "pptx" | "odp" => FileIcon::Slides,
            "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "zst" => FileIcon::Archive,
            "txt" | "md" | "log" | "nfo" | "ini" | "cfg" => FileIcon::Text,
            "rs" | "js" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "cpp" | "h" | "hpp" | "cs" | "java" | "kt" | "toml" | "json" | "yaml" | "yml" | "xml" | "html" | "css" | "sql" | "sh" | "ps1" | "bat" | "slint" => FileIcon::Code,
            "exe" | "msi" | "appx" | "msix" => FileIcon::Exe,
            _ => FileIcon::Unknown,
        }
    }

    fn bytes(self) -> &'static [u8] {
        match self {
            FileIcon::Folder => RAW.folder,
            FileIcon::Drive => RAW.drive,
            FileIcon::Image => RAW.image,
            FileIcon::Video => RAW.video,
            FileIcon::Audio => RAW.audio,
            FileIcon::Pdf => RAW.pdf,
            FileIcon::Doc => RAW.doc,
            FileIcon::Sheet => RAW.sheet,
            FileIcon::Slides => RAW.slides,
            FileIcon::Archive => RAW.archive,
            FileIcon::Text => RAW.text,
            FileIcon::Code => RAW.code,
            FileIcon::Exe => RAW.exe,
            FileIcon::Unknown => RAW.unknown,
        }
    }
}

thread_local! {
    static BITMAPS: std::cell::RefCell<HashMap<FileIcon, Option<Rc<Bitmap>>>> = std::cell::RefCell::new(HashMap::new());
}

static PIXELS: OnceLock<Mutex<HashMap<FileIcon, Option<(u32, u32, Vec<u8>)>>>> = OnceLock::new();

pub fn get(icon: FileIcon) -> Option<Rc<Bitmap>> {
    BITMAPS.with(|map| {
        let mut m = map.borrow_mut();
        if let Some(cached) = m.get(&icon) {
            return cached.clone();
        }
        let cache = PIXELS.get_or_init(|| Mutex::new(HashMap::new()));
        let decoded = {
            let mut g = cache.lock().unwrap();
            g.entry(icon)
                .or_insert_with(|| decode(icon.bytes(), 64).ok().map(|p| (p.w, p.h, p.bgra)))
                .clone()
        };
        let bmp = decoded.map(|(w, h, bgra)| Bitmap::new(w, h, bgra));
        m.insert(icon, bmp.clone());
        bmp
    })
}
