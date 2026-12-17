//! WinHTTP ile basit HTTPS GET (yönlendirmeler otomatik izlenir, sistem proxy ayarları kullanılır).

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;

use super::wide;

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn split_url(url: &str) -> Result<(String, String), String> {
    let rest = url.strip_prefix("https://").ok_or("yalnızca https adresleri desteklenir")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if host.is_empty() || host.contains(':') {
        return Err(format!("geçersiz adres: {url}"));
    }
    Ok((host.to_string(), path.to_string()))
}

/// URL'yi indirir. `progress(alınan, toplam)` her parçada çağrılır (toplam bilinmiyorsa 0).
pub fn get(url: &str, accept: Option<&str>, mut progress: impl FnMut(u64, u64)) -> Result<Vec<u8>, String> {
    let (host, path) = split_url(url)?;
    let agent = wide(&format!("Parsel/{}", crate::config::VERSION));
    unsafe {
        let mut session = Handle(WinHttpOpen(PCWSTR(agent.as_ptr()), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        if session.0.is_null() {
            session = Handle(WinHttpOpen(PCWSTR(agent.as_ptr()), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, PCWSTR::null(), PCWSTR::null(), 0));
        }
        if session.0.is_null() {
            return Err("bağlantı açılamadı".into());
        }
        let _ = WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000);
        let h = wide(&host);
        let conn = Handle(WinHttpConnect(session.0, PCWSTR(h.as_ptr()), 443, 0));
        if conn.0.is_null() {
            return Err(format!("{host} adresine bağlanılamadı"));
        }
        let verb = wide("GET");
        let p = wide(&path);
        let req = Handle(WinHttpOpenRequest(conn.0, PCWSTR(verb.as_ptr()), PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE));
        if req.0.is_null() {
            return Err("istek oluşturulamadı".into());
        }
        if let Some(a) = accept {
            let hdr: Vec<u16> = format!("Accept: {a}\r\n").encode_utf16().collect();
            let _ = WinHttpAddRequestHeaders(req.0, &hdr, WINHTTP_ADDREQ_FLAG_ADD);
        }
        WinHttpSendRequest(req.0, None, None, 0, 0, 0).map_err(|e| format!("istek gönderilemedi: {}", e.message()))?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut()).map_err(|e| format!("yanıt alınamadı: {}", e.message()))?;
        let mut status: u32 = 0;
        let mut len = 4u32;
        let _ = WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut len,
            std::ptr::null_mut(),
        );
        let mut total: u32 = 0;
        let mut len2 = 4u32;
        let _ = WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut total as *mut u32 as *mut c_void),
            &mut len2,
            std::ptr::null_mut(),
        );
        let mut body = Vec::with_capacity(total as usize);
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut avail).map_err(|e| format!("indirme kesildi: {}", e.message()))?;
            if avail == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + avail as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(req.0, body[start..].as_mut_ptr() as *mut c_void, avail, &mut read).map_err(|e| format!("indirme kesildi: {}", e.message()))?;
            body.truncate(start + read as usize);
            progress(body.len() as u64, total as u64);
            if body.len() > 300 * 1024 * 1024 {
                return Err("dosya beklenenden çok büyük".into());
            }
        }
        if status == 403 || status == 429 {
            return Err("GitHub istek sınırına ulaşıldı, daha sonra tekrar deneyin".into());
        }
        if status == 404 {
            return Err("bulunamadı (depo adı doğru mu, en az bir sürüm yayınlandı mı?)".into());
        }
        if !(200..300).contains(&status) {
            return Err(format!("sunucu {status} döndürdü"));
        }
        Ok(body)
    }
}
