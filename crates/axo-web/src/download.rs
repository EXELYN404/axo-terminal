//! Downloads: one workspace file, or the whole project as a zip.
//!
//! The WebView's DownloadListener cannot send an Authorization header, so these
//! routes accept the same `?token=` the preview iframe already uses, and answer
//! with `Content-Disposition: attachment` so the shell hands the bytes to the
//! system download manager instead of rendering them.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;

use crate::{authorized, hermes::safe_join, AppState};

/// Both archives are built in memory, so they are capped: a phone with 2 GB
/// cannot afford a checkout-sized buffer, and a silently truncated zip is worse
/// than a refusal. Oversized requests get 413 with a hint instead.
const MAX_ENTRIES: usize = 4000;
const MAX_BYTES: u64 = 48 * 1024 * 1024;
const MAX_FILE_BYTES: u64 = 96 * 1024 * 1024;
const SKIP_DIRS: [&str; 6] = [".git", "node_modules", "target", "dist", "build", ".next"];

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/download/file", get(download_file))
        .route("/api/download/project", get(download_project))
}

fn query_token(query: &std::collections::HashMap<String, String>) -> Option<&str> {
    query.get("token").map(String::as_str)
}

fn unauthorised() -> Response {
    (StatusCode::UNAUTHORIZED, "AXO AGENT: token required (?token=…)").into_response()
}

/// RFC 5987 filename, so an Indonesian or emoji file name survives the trip
/// through the download manager.
fn attachment(name: &str) -> HeaderValue {
    let ascii: String = name
        .chars()
        .map(|ch| if ch.is_ascii_graphic() || ch == ' ' { ch } else { '_' })
        .collect();
    let mut encoded = String::new();
    for byte in name.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char)
            }
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    let value = format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}");
    HeaderValue::from_str(&value).unwrap_or_else(|_| HeaderValue::from_static("attachment"))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "axo-file".to_string())
}

async fn download_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Response {
    if !authorized(&state, &headers, query_token(&query)) {
        return unauthorised();
    }
    let Some(raw) = query.get("path").filter(|value| !value.trim().is_empty()) else {
        return (StatusCode::BAD_REQUEST, "path is required").into_response();
    };
    let Some(path) = safe_join(&state.config.workspace, raw) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !path.is_file() {
        return (StatusCode::BAD_REQUEST, "not a file").into_response();
    }
    match tokio::fs::metadata(&path).await {
        Ok(meta) if meta.len() > MAX_FILE_BYTES => return too_large("file"),
        Ok(_) => {}
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    }
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut response = ([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response();
    let head = response.headers_mut();
    head.insert(header::CONTENT_DISPOSITION, attachment(&file_name(&path)));
    head.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    head.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<(PathBuf, String)>, bytes: &mut u64) -> bool {
    let Ok(listing) = std::fs::read_dir(dir) else { return true };
    let mut children: Vec<PathBuf> = listing.flatten().map(|entry| entry.path()).collect();
    children.sort();
    for path in children {
        if out.len() >= MAX_ENTRIES || *bytes >= MAX_BYTES {
            return false;
        }
        let name = path.file_name().map(|value| value.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) {
            continue;
        }
        // A symlink can point outside the workspace; skip rather than follow.
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if !walk(&path, root, out, bytes) {
                return false;
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        *bytes += meta.len();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push((path, relative));
    }
    true
}

/// Still an attachment: the shell triggers these routes with an anchor, and a
/// plain-text reply would replace the app with an error page instead.
fn too_large(what: &str) -> Response {
    let body = format!("AXO AGENT: {what} too large for one download; pick a smaller folder");
    let mut response = (StatusCode::PAYLOAD_TOO_LARGE, body).into_response();
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("attachment; filename=\"axo-download-error.txt\""),
    );
    response
}

async fn download_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<std::collections::HashMap<String, String>>,
) -> Response {
    if !authorized(&state, &headers, query_token(&query)) {
        return unauthorised();
    }
    let root = match query.get("path").filter(|value| !value.trim().is_empty()) {
        Some(raw) => match safe_join(&state.config.workspace, raw) {
            Some(path) if path.is_dir() => path,
            _ => return (StatusCode::BAD_REQUEST, "not a directory").into_response(),
        },
        None => state.config.workspace.clone(),
    };

    let archive_name = match query.get("path").filter(|value| !value.trim().is_empty()) {
        Some(_) => format!("{}.zip", file_name(&root)),
        None => "axo-project.zip".to_string(),
    };

    let built = tokio::task::spawn_blocking(move || build_zip(&root)).await;
    let bytes = match built {
        Ok(Ok(Some(bytes))) => bytes,
        Ok(Ok(None)) => return too_large("project"),
        _ => return (StatusCode::INTERNAL_SERVER_ERROR, "could not build the archive").into_response(),
    };

    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    let head = response.headers_mut();
    head.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/zip"));
    head.insert(header::CONTENT_DISPOSITION, attachment(&archive_name));
    head.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    head.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// `None` means the tree is over the cap; the caller answers 413 rather than
/// hand back half a project.
fn build_zip(root: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let mut files = Vec::new();
    let mut bytes = 0;
    if !walk(root, root, &mut files, &mut bytes) {
        return Ok(None);
    }

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o644);
        for (path, relative) in files {
            let Ok(data) = std::fs::read(&path) else { continue };
            if zip.start_file(relative, options).is_err() {
                continue;
            }
            let _ = zip.write_all(&data);
        }
        zip.finish()?;
    }
    Ok(Some(cursor.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("axo-dl-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("index.html"), "<h1>hi</h1>").unwrap();
        std::fs::write(dir.join("src/app.js"), "console.log(1)").unwrap();
        std::fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        std::fs::write(dir.join("node_modules/pkg/index.js"), "ignored").unwrap();
        dir
    }

    #[test]
    fn archive_holds_the_project_and_skips_dependencies() {
        let root = scratch("zip");
        let bytes = build_zip(&root).unwrap().expect("small tree is under the cap");
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let names: Vec<String> = (0..archive.len())
            .map(|index| archive.by_index(index).unwrap().name().unwrap().to_string())
            .collect();
        assert!(names.contains(&"index.html".to_string()), "{names:?}");
        assert!(names.contains(&"src/app.js".to_string()), "{names:?}");
        assert!(!names.iter().any(|name| name.starts_with("node_modules")), "{names:?}");

        let mut body = String::new();
        use std::io::Read;
        archive.by_name("index.html").unwrap().read_to_string(&mut body).unwrap();
        assert_eq!(body, "<h1>hi</h1>");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_oversized_tree_is_refused_rather_than_truncated() {
        let root = scratch("big");
        std::fs::write(root.join("big.bin"), vec![0u8; 4096]).unwrap();
        let mut files = Vec::new();
        let mut bytes = MAX_BYTES;
        assert!(!walk(&root, &root, &mut files, &mut bytes));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn attachment_header_survives_unicode_names() {
        let value = attachment("nota-üang 1.html");
        let text = value.to_str().unwrap();
        assert!(text.starts_with("attachment; filename=\"nota-_ang 1.html\""));
        assert!(text.contains("filename*=UTF-8''nota-%C3%BCang%201.html"));
    }
}
