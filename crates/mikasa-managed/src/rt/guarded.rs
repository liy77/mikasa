//! The HTTP access a host grants to `@http_guarded`. Without a grant every request is denied.
use super::{alloc, err_str, int, string, want_int, want_str, Obj, V};
use astra_vm::guarded_http::HttpGrant;

static mut GRANT: Option<HttpGrant> = None;

/// Called by the host before the program starts.
#[allow(static_mut_refs)]
pub fn grant(origin: &str, connect_ip: Option<std::net::IpAddr>) -> Result<(), String> {
    let granted = HttpGrant::new(origin, connect_ip).map_err(str::to_owned)?;
    unsafe { GRANT = Some(granted) };
    Ok(())
}

#[allow(static_mut_refs)]
pub fn get(a: &[V]) -> V {
    // Only programs that import `@http_guarded` get here.
    if cfg!(feature = "bare") {
        return err_str("http_denied");
    }
    let Some(grant) = (unsafe { GRANT.as_ref() }) else {
        return err_str("http_denied");
    };
    match grant.get_text(want_str(a[0]), want_int(a[1]), want_int(a[2])) {
        Ok(r) => {
            let body = string(r.body);
            alloc(Obj::Tuple(vec![int(i64::from(r.status)), body]))
        }
        Err(reason) => err_str(reason),
    }
}
