//! Reads native Windows file and image clipboard formats on explicit paste.

use crate::api::StagedAttachment;
use clipboard_win::{Clipboard, formats, get, is_format_avail, register_format};
use std::{io::Cursor, path::PathBuf};

const MAX_IMAGE_BYTES: usize = 24 * 1024 * 1024;

fn format(name: &str) -> Option<u32> {
    register_format(name).map(|registered| registered.get())
}

pub fn has_media() -> bool {
    is_format_avail(formats::CF_HDROP)
        || ["GIF", "PNG"].iter().filter_map(|name| format(name)).any(is_format_avail)
        || is_format_avail(formats::CF_BITMAP)
}

pub fn read() -> anyhow::Result<Vec<StagedAttachment>> {
    let (bytes, kind, name) = {
        let _clipboard = Clipboard::new_attempts(5)
            .map_err(|_| anyhow::anyhow!("Windows clipboard is busy. Try pasting again."))?;
        if is_format_avail(formats::CF_HDROP) {
            let files = get::<Vec<PathBuf>, _>(formats::FileList)
                .map_err(|_| anyhow::anyhow!("Couldn't read the copied file list."))?;
            return Ok(files.into_iter().take(10).map(StagedAttachment::File).collect());
        }
        if let Some((kind, name, id)) = [
            (image::ImageFormat::Gif, "pasted-image.gif", format("GIF")),
            (image::ImageFormat::Png, "pasted-image.png", format("PNG")),
        ].into_iter().find_map(|(kind, name, id)| {
            id.filter(|id| is_format_avail(*id)).map(|id| (kind, name, id))
        }) {
            let bytes = get::<Vec<u8>, _>(formats::RawData(id))
                .map_err(|_| anyhow::anyhow!("Couldn't read the copied image."))?;
            (bytes, kind, name)
        } else {
            let bytes = get::<Vec<u8>, _>(formats::Bitmap)
                .map_err(|_| anyhow::anyhow!("Couldn't read the copied image."))?;
            (bytes, image::ImageFormat::Bmp, "pasted-image.png")
        }
    };
    if bytes.len() > MAX_IMAGE_BYTES {
        anyhow::bail!("The clipboard image exceeds 24 MiB. Save it to a file and attach it.");
    }
    let bytes = match kind {
        image::ImageFormat::Png if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => bytes,
        image::ImageFormat::Gif if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") => bytes,
        image::ImageFormat::Bmp => {
            let mut reader = image::ImageReader::with_format(Cursor::new(bytes), kind);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            let mut png = Cursor::new(Vec::new());
            reader.decode()?.write_to(&mut png, image::ImageFormat::Png)?;
            png.into_inner()
        }
        _ => anyhow::bail!("Windows supplied an unsupported clipboard image."),
    };
    if bytes.len() > MAX_IMAGE_BYTES {
        anyhow::bail!("The converted image exceeds 24 MiB. Save it to a file and attach it.");
    }
    Ok(vec![StagedAttachment::ClipboardImage { name, bytes: bytes.into() }])
}
