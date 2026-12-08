//! HTTPS downloads through Windows' WinHTTP (plan.md 6.14): the system's
//! proxy settings and certificate store, and no new dependency.
//!
//! Only `https://` addresses are fetched. WinHTTP follows redirects itself
//! (GitHub sends release files from another host), but never from HTTPS to
//! plain HTTP.

use std::ffi::c_void;
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR};

/// Gives up on a server that does not answer within this many milliseconds.
const TIMEOUT_MS: i32 = 30_000;

/// An `https://` address split for WinHTTP.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Url {
    host: String,
    port: u16,
    /// Path and query, starting with `/`.
    path: String,
}

fn parse_url(url: &str) -> Result<Url, String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("not an https:// address: {url}"))?;
    let (authority, path) = match rest.find(['/', '?']) {
        Some(at) => (&rest[..at], &rest[at..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (
            host,
            port.parse()
                .map_err(|_| format!("bad port in address: {url}"))?,
        ),
        None => (authority, 443),
    };
    let valid_host = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    if !valid_host || authority.contains('@') {
        return Err(format!("bad host in address: {url}"));
    }
    let path = if path.starts_with('?') {
        format!("/{path}")
    } else {
        path.to_owned()
    };
    Ok(Url {
        host: host.to_owned(),
        port,
        path,
    })
}

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void, what: &str) -> Result<Self, String> {
        if raw.is_null() {
            Err(format!(
                "{what} failed: {}",
                windows::core::Error::from_thread()
            ))
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP and is closed once.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Fetches `url` with `GET`, with the extra `headers` (`Name: value`
/// lines). Fails on an error status or a body over `limit` bytes.
/// `progress` hears the bytes received so far.
pub fn get(
    url: &str,
    user_agent: &str,
    headers: &[&str],
    limit: usize,
    mut progress: impl FnMut(usize),
) -> Result<Vec<u8>, String> {
    let url = parse_url(url)?;
    let agent = HSTRING::from(user_agent);
    let host = HSTRING::from(url.host.as_str());
    let path = HSTRING::from(url.path.as_str());
    // SAFETY: each call gets live handles from the calls before it and
    // buffers that outlive it; the handles close when dropped, the request
    // before the connection before the session.
    unsafe {
        let session = Handle::new(
            WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ),
            "starting WinHTTP",
        )?;
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)
            .map_err(|error| format!("setting timeouts failed: {error}"))?;
        let connection = Handle::new(WinHttpConnect(session.0, &host, url.port, 0), "connecting")?;
        let request = Handle::new(
            WinHttpOpenRequest(
                connection.0,
                windows::core::w!("GET"),
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ),
            "opening the request",
        )?;
        if !headers.is_empty() {
            let text: Vec<u16> = headers.join("\r\n").encode_utf16().collect();
            WinHttpAddRequestHeaders(request.0, &text, WINHTTP_ADDREQ_FLAG_ADD)
                .map_err(|error| format!("adding headers failed: {error}"))?;
        }
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)
            .map_err(|error| format!("could not reach {}: {error}", url.host))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|error| format!("no answer from {}: {error}", url.host))?;

        let mut status = 0u32;
        let mut size = size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(|error| format!("could not read the answer's status: {error}"))?;
        if !(200..300).contains(&status) {
            return Err(format!("{} answered with status {status}", url.host));
        }

        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available)
                .map_err(|error| format!("download interrupted: {error}"))?;
            if available == 0 {
                break;
            }
            let start = body.len();
            if start + available as usize > limit {
                return Err(format!("the download is larger than {limit} bytes"));
            }
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast(),
                available,
                &mut read,
            )
            .map_err(|error| format!("download interrupted: {error}"))?;
            body.truncate(start + read as usize);
            progress(body.len());
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_https_addresses() {
        assert_eq!(
            parse_url("https://api.example.invalid/repos/a/b/releases?per_page=20"),
            Ok(Url {
                host: "api.example.invalid".into(),
                port: 443,
                path: "/repos/a/b/releases?per_page=20".into(),
            })
        );
        assert_eq!(
            parse_url("https://example.invalid:8443"),
            Ok(Url {
                host: "example.invalid".into(),
                port: 8443,
                path: "/".into(),
            })
        );
        assert_eq!(
            parse_url("https://example.invalid?x=1").unwrap().path,
            "/?x=1"
        );
        for bad in [
            "http://example.invalid/",
            "https:///path",
            "https://user@example.invalid/",
            "https://example.invalid:port/",
            "file:///C:/x",
        ] {
            assert!(parse_url(bad).is_err(), "{bad}");
        }
    }
}
