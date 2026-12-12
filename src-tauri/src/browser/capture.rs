//! Page screenshots (T-065): WebView2's `CapturePreview` into an in-memory stream, as PNG.
//! Used by the panel (a still of the page shown while a hub dialog, menu or toast covers the
//! native webview) and by the agent's `browser_screenshot` tool. Windows only.

use tauri::{AppHandle, Manager};

/// PNG bytes of what the page shows right now.
#[cfg(windows)]
pub fn capture_png(app: &AppHandle, label: &str) -> Result<Vec<u8>, String> {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use webview2_com::CapturePreviewCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG;
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;

    let wv = app.get_webview(label).ok_or("The browser isn't open.")?;
    let (tx, rx) = channel::<Result<Vec<u8>, String>>();
    wv.with_webview(move |platform| {
        // SAFETY: COM calls on the controller Tauri hands us, on its thread; the stream
        // lives until the completion handler has read it. Failures send an error.
        unsafe {
            let started = (|| -> Result<(), String> {
                let core = platform
                    .controller()
                    .CoreWebView2()
                    .map_err(|e| e.to_string())?;
                let stream =
                    CreateStreamOnHGlobal(HGLOBAL::default(), true).map_err(|e| e.to_string())?;
                let reader = stream.clone();
                let tx_done = tx.clone();
                let handler = CapturePreviewCompletedHandler::create(Box::new(move |res| {
                    let _ = tx_done.send(match res {
                        Ok(()) => read_stream(&reader),
                        Err(e) => Err(e.to_string()),
                    });
                    Ok(())
                }));
                core.CapturePreview(
                    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                    &stream,
                    &handler,
                )
                .map_err(|e| e.to_string())
            })();
            if let Err(e) = started {
                let _ = tx.send(Err(e));
            }
        }
    })
    .map_err(|e| e.to_string())?;
    rx.recv_timeout(Duration::from_secs(10))
        .map_err(|_| "The page didn't give a screenshot in time.".to_string())?
}

/// Reads a whole in-memory stream from its start.
#[cfg(windows)]
unsafe fn read_stream(stream: &windows::Win32::System::Com::IStream) -> Result<Vec<u8>, String> {
    use windows::Win32::System::Com::{STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
    unsafe {
        let mut stat = STATSTG::default();
        stream
            .Stat(&mut stat, STATFLAG_NONAME)
            .map_err(|e| e.to_string())?;
        let len = stat.cbSize as usize;
        if len == 0 || len > 32 * 1024 * 1024 {
            return Err("The screenshot came back empty or too large.".into());
        }
        stream
            .Seek(0, STREAM_SEEK_SET, None)
            .map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; len];
        let mut read = 0u32;
        stream
            .Read(buf.as_mut_ptr().cast(), len as u32, Some(&mut read))
            .ok()
            .map_err(|e| e.to_string())?;
        buf.truncate(read as usize);
        Ok(buf)
    }
}

#[cfg(not(windows))]
pub fn capture_png(_: &AppHandle, _: &str) -> Result<Vec<u8>, String> {
    Err("Screenshots are available on Windows only.".into())
}

/// Standard base64 (the MCP image block and the panel's data URL need it).
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard_vectors() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
    }
}
