// SPDX-License-Identifier: GPL-3.0-or-later
//! Synchronous, anonymous HTTPS for the updater worker only.
use std::{
    ffi::c_void,
    io::{self, ErrorKind, Read},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{Win32::Networking::WinHttp::*, w};

// GitHub's public release redirect is independent of the anonymous API quota.
// Inspect the label locally; never follow it as an arbitrary URL.
pub(super) fn latest_location() -> io::Result<String> {
    get(
        "github.com",
        "/rede97/TerraTerm/releases/latest",
        Instant::now() + Duration::from_secs(60),
    )?
    .location()
}

pub(super) fn release_feed() -> io::Result<String> {
    const LIMIT: u64 = 1024 * 1024;
    let response = get(
        "github.com",
        "/rede97/TerraTerm/releases.atom",
        Instant::now() + Duration::from_secs(60),
    )?;
    if response.redirect {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut xml = String::new();
    response.take(LIMIT + 1).read_to_string(&mut xml)?;
    if xml.len() as u64 > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(xml)
}

pub(super) fn asset(path: &str) -> io::Result<(impl Read + use<>, u64)> {
    let deadline = Instant::now() + Duration::from_secs(900);
    let mut response = get("github.com", path, deadline)?;
    if response.redirect {
        let url = response.location()?;
        let (host, path) = cdn(&url)?;
        response = get(host, path, deadline)?;
    }
    if response.redirect {
        return Err(ErrorKind::InvalidData.into());
    }
    let size = number(&response.request, WINHTTP_QUERY_CONTENT_LENGTH)?;
    Ok((response, u64::from(size)))
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> io::Result<Self> {
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(raw))
    }

    fn option(&self, key: u32, value: u32) -> io::Result<()> {
        // SAFETY: both request options take a DWORD copied during this call.
        unsafe {
            check(WinHttpSetOption(
                self.0,
                key,
                (&raw const value).cast(),
                size_of::<u32>() as u32,
            ))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: each non-null handle has a single owner.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn check(ok: i32) -> io::Result<()> {
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct Response {
    redirect: bool,
    // Drop children before their parents, including on transfer errors.
    request: Handle,
    _connection: Handle,
    _session: Handle,
    deadline: Instant,
}

impl Response {
    fn location(&self) -> io::Result<String> {
        if !self.redirect {
            return Err(ErrorKind::InvalidData.into());
        }
        let mut location = [0u16; 4096];
        let mut bytes = size_of_val(&location) as u32;
        // SAFETY: WinHTTP returns the UTF-16 length in bytes excluding NUL.
        unsafe {
            check(WinHttpQueryHeaders(
                self.request.0,
                WINHTTP_QUERY_LOCATION,
                null(),
                location.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            ))?;
        }
        String::from_utf16(&location[..bytes as usize / 2])
            .map_err(|_| ErrorKind::InvalidData.into())
    }
}

fn number(request: &Handle, key: u32) -> io::Result<u32> {
    let mut value = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    // SAFETY: numeric WinHTTP queries write one DWORD.
    unsafe {
        check(WinHttpQueryHeaders(
            request.0,
            key | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut value).cast(),
            &mut bytes,
            null_mut(),
        ))?;
    }
    Ok(value)
}

impl Read for Response {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if Instant::now() >= self.deadline {
            return Err(ErrorKind::TimedOut.into());
        }
        let mut count = 0;
        // SAFETY: the request is synchronous and the writable slice lives through the call.
        unsafe {
            check(WinHttpReadData(
                self.request.0,
                buf.as_mut_ptr().cast(),
                buf.len().min(u32::MAX as usize) as u32,
                &mut count,
            ))?;
        }
        Ok(count as usize)
    }
}

fn get(host: &str, path: &str, deadline: Instant) -> io::Result<Response> {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    // SAFETY: WinHTTP is synchronous. All strings are NUL-terminated, output
    // pointers are sized in bytes, and parent handles outlive the response.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("TerraTerm"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 5_000, 10_000, 15_000, 20_000))?;
        let connection = Handle::new(WinHttpConnect(
            session.0,
            wide(host).as_ptr(),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            wide(path).as_ptr(),
            null(),
            null(),
            [w!("*/*"), null()].as_ptr(),
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
        ))?;
        request.option(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES,
        )?;
        request.option(
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH,
        )?;
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        let redirect = match number(&request, WINHTTP_QUERY_STATUS_CODE)? {
            200 => false,
            301 | 302 | 303 | 307 | 308 => true,
            404 => return Err(ErrorKind::NotFound.into()),
            403 | 429 => return Err(ErrorKind::PermissionDenied.into()),
            _ => return Err(ErrorKind::Other.into()),
        };
        Ok(Response {
            redirect,
            request,
            _connection: connection,
            _session: session,
            deadline,
        })
    }
}

fn cdn(url: &str) -> io::Result<(&str, &str)> {
    let https = url.strip_prefix("https://").ok_or(ErrorKind::InvalidData)?;
    let (host, path) = https.split_at(https.find('/').ok_or(ErrorKind::InvalidData)?);
    if !matches!(
        host,
        "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
    ) || path.starts_with("//")
        || path.contains(['\\', '#'])
        || !path.bytes().all(|b| b.is_ascii_graphic())
    {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok((host, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_https_release_hosts_can_receive_the_signed_path() {
        let domain = "release-assets.githubusercontent.com";
        let path = "/github-production-release-asset/123/a?sig=%2F&sp=r";
        let url = format!("https://{domain}{path}");
        assert_eq!(cdn(&url).unwrap(), (domain, path));
        for url in [
            format!("http://{domain}/a"),
            format!("https://{domain}.example/a"),
            format!("https://{domain}@example.org/a"),
            format!("https://{domain}:80/a"),
            format!("https://{domain}//example.org/a"),
            format!("https://{domain}/a\r\nX: bad"),
            format!("https://{domain}/a\0b"),
        ] {
            assert!(cdn(&url).is_err());
        }
    }
}
