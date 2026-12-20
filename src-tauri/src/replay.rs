use crate::recorder::parse_http_range;
use crate::AppState;
use std::io::{self, Read, Seek, SeekFrom};
use tauri::http::{header, Method, Request, Response, StatusCode};
use tauri::{AppHandle, Manager};

const MAX_CHUNK: u64 = 4 * 1024 * 1024;
type Reply = Response<Vec<u8>>;

fn base(status: StatusCode) -> tauri::http::response::Builder {
    Response::builder()
        .status(status)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            "Content-Range, Accept-Ranges",
        )
        .header(header::CACHE_CONTROL, "no-store")
}

fn empty(status: StatusCode) -> Reply {
    base(status).body(Vec::new()).unwrap()
}

pub(crate) fn serve_recording_protocol(app: &AppHandle, request: Request<Vec<u8>>) -> Reply {
    let state = app.state::<AppState>();
    serve(&request, |id| {
        let storage = state
            .storage
            .lock()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        storage
            .get_recording(id)
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
            .map(|rec| rec.file_path)
            .ok_or(StatusCode::NOT_FOUND)
    })
}

fn serve(
    request: &Request<Vec<u8>>,
    resolve: impl FnOnce(&str) -> Result<String, StatusCode>,
) -> Reply {
    if request.method() == Method::OPTIONS {
        return base(StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "Range")
            .body(Vec::new())
            .unwrap();
    }
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return base(StatusCode::METHOD_NOT_ALLOWED)
            .header(header::ALLOW, "GET, HEAD, OPTIONS")
            .body(Vec::new())
            .unwrap();
    }
    let id = request.uri().path().trim_start_matches('/');
    if id.is_empty() || id.contains('/') {
        return empty(StatusCode::BAD_REQUEST);
    }
    // Resolve IDs through SQLite, release its guard before doing file I/O.
    let path = match resolve(id) {
        Ok(path) => path,
        Err(status) => return empty(status),
    };
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return empty(StatusCode::NOT_FOUND),
        Err(_) => return empty(StatusCode::SERVICE_UNAVAILABLE),
    };
    let Ok(metadata) = file.metadata() else {
        return empty(StatusCode::INTERNAL_SERVER_ERROR);
    };
    read_slice(request, &mut file, metadata.len())
}

fn read_slice(request: &Request<Vec<u8>>, file: &mut (impl Read + Seek), total: u64) -> Reply {
    if total == 0 {
        return empty(StatusCode::UNPROCESSABLE_ENTITY);
    }
    let video = |status| base(status).header(header::CONTENT_TYPE, "video/mp4");
    if request.method() == Method::HEAD {
        return video(StatusCode::OK)
            .header(header::CONTENT_LENGTH, total)
            .body(Vec::new())
            .unwrap();
    }
    let range = request.headers().get(header::RANGE);
    let (start, requested_end) = match range {
        None => (0, total - 1),
        Some(value) => {
            let parsed = value.to_str().ok().and_then(|s| parse_http_range(s, total));
            let Some(bounds) = parsed else {
                return base(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                    .body(Vec::new())
                    .unwrap();
            };
            bounds
        }
    };
    let end = requested_end.min(start.saturating_add(MAX_CHUNK - 1));
    let len = end - start + 1;
    let mut bytes = vec![0; len as usize];
    if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut bytes).is_err() {
        return empty(StatusCode::INTERNAL_SERVER_ERROR);
    }
    let response = if range.is_some() || len < total {
        video(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {start}-{end}/{total}"),
        )
    } else {
        video(StatusCode::OK)
    };
    response
        .header(header::CONTENT_LENGTH, len)
        .body(bytes)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn request(range: &str) -> Request<Vec<u8>> {
        let mut builder = Request::builder().uri("/fixture?v=2");
        if !range.is_empty() {
            builder = builder.header(header::RANGE, range);
        }
        builder.body(Vec::new()).unwrap()
    }

    #[test]
    fn long_video_reassembles_without_overlaps_or_missing_bytes() {
        let size = 2 * MAX_CHUNK + 137;
        let original: Vec<_> = (0..size).map(|i| (i % 251) as u8).collect();
        let mut file = Cursor::new(&original);
        for start in [0, MAX_CHUNK, 2 * MAX_CHUNK] {
            let range = if start == 0 {
                String::new()
            } else {
                format!("bytes={start}-")
            };
            let r = read_slice(&request(&range), &mut file, size);
            let end = (start + MAX_CHUNK).min(size);
            assert_eq!(r.status(), 206);
            assert_eq!(
                r.headers()["content-range"],
                format!("bytes {start}-{}/{size}", end - 1)
            );
            assert_eq!(r.headers()["content-length"], (end - start).to_string());
            assert_eq!(r.body(), &original[start as usize..end as usize]);
        }
        let r = read_slice(&request("bytes=4194303-4194305"), &mut file, size);
        assert_eq!(r.body(), &original[4194303..4194306]);
        let r = read_slice(&request("bytes=-2"), &mut file, size);
        assert_eq!(r.body(), &original[original.len() - 2..]);
    }

    #[test]
    fn head_preserves_64_bit_size_and_invalid_ranges_do_not_read() {
        let mut f = Cursor::new(Vec::<u8>::new());
        let size = (1u64 << 33) + 123;
        let head = Request::head("/fixture").body(Vec::new()).unwrap();
        let r = read_slice(&head, &mut f, size);
        assert_eq!(r.status(), 200);
        assert_eq!(r.headers()["content-length"], size.to_string());
        assert!(r.body().is_empty());
        assert_eq!(
            parse_http_range("bytes=8589934592-", size),
            Some((1 << 33, size - 1))
        );
        for range in [
            "bytes=-0",
            "bytes=8-3",
            "bytes=9999999999-",
            "bytes=+2-5",
            "invalid",
            "bytes=1-3,5-7",
        ] {
            let r = read_slice(&request(range), &mut f, size);
            assert_eq!(r.status(), 416, "{range}");
            assert_eq!(r.headers()["content-range"], format!("bytes */{size}"));
            assert!(r.body().is_empty());
        }
    }

    #[test]
    fn missing_empty_truncated_and_small_files_are_distinct() {
        let req = request("");
        assert_eq!(
            serve(&req, |id| {
                assert_eq!(id, "fixture");
                Err(StatusCode::NOT_FOUND)
            })
            .status(),
            404
        );
        assert_eq!(serve(&req, |_| Ok(String::new())).status(), 404);
        assert_eq!(
            serve(&req, |_| Err(StatusCode::SERVICE_UNAVAILABLE)).status(),
            503
        );
        let mut file = Cursor::new(b"tiny");
        assert_eq!(read_slice(&req, &mut file, 0).status(), 422);
        assert_eq!(read_slice(&req, &mut file, 6).status(), 500);
        let r = read_slice(&req, &mut file, 4);
        assert_eq!(r.status(), 200);
        assert_eq!(r.body(), b"tiny");
        assert_eq!(r.headers()["accept-ranges"], "bytes");
    }

    #[test]
    fn preflight_and_invalid_requests_do_not_touch_storage() {
        for (method, path, expected) in [
            ("OPTIONS", "/fixture", 204),
            ("POST", "/fixture", 405),
            ("GET", "/", 400),
            ("GET", "/fixture/extra", 400),
        ] {
            let req = Request::builder()
                .method(method)
                .uri(path)
                .body(Vec::new())
                .unwrap();
            let r = serve(&req, |_| panic!("unexpected database access"));
            assert_eq!(r.status(), expected);
            assert_eq!(r.headers()["access-control-allow-origin"], "*");
        }
    }
}
