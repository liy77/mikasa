//! Sealed native synchronization operations. Only named AOT imports can link these.
use mikasa_syntax::program::ImportKind;

pub(crate) const SPAWN_PREFIX: &str = "<native sync spawn:";
pub(crate) const SPAWN_NOARG_PREFIX: &str = "<native sync spawn noarg:";
pub(crate) const JOIN: &str = "<native sync join>";
pub(crate) const YIELD: &str = "<native sync yield>";
pub(crate) const EXPORTS: &[&str] = &[
    "spawn",
    "spawn_with",
    "join",
    "yield_now",
    "current_thread_id",
    "mutex_guard",
    "rwlock_read_guard",
    "rwlock_write_guard",
    "Arc",
    "spawn_arc",
    "mutex_try_lock",
    "mutex_lock",
    "mutex_unlock",
    "mutex_get",
    "mutex_set",
    "rwlock_read",
    "rwlock_write",
    "rwlock_add",
    "rwlock_try_read_lock",
    "rwlock_read_lock",
    "rwlock_read_unlock",
    "rwlock_read_get",
    "rwlock_try_write_lock",
    "rwlock_write_lock",
    "rwlock_write_unlock",
    "rwlock_write_get",
    "rwlock_write_set",
    "once_set",
    "once_is_initialized",
    "once_get",
    "once_call",
    "barrier_wait",
    "condvar_wait",
    "condvar_notify_one",
    "condvar_notify_all",
    "channel_try_send",
    "channel_send",
    "channel_try_recv",
    "channel_recv",
    "channel_close",
    "channel_is_closed",
    "arc_new",
    "arc_clone",
    "arc_get",
    "arc_drop",
    "arc_downgrade",
    "weak_clone",
    "weak_drop",
    "weak_upgrade",
];
pub(crate) const TID: &str = "<native sync tid>";
pub(crate) const FAIL: &str = "<native sync fail>";
pub(crate) const LOAD: &str = "<native sync cell load>";
pub(crate) const STORE: &str = "<native sync cell store>";
pub(crate) const CAS: &str = "<native sync cell cas>";
/// Waits a while for a cell to stop holding the given value.
pub(crate) const WAIT: &str = "<native sync cell wait>";
pub(crate) const TEXT_LOAD: &str = "<native sync cell text load>";
pub(crate) const TEXT_STORE: &str = "<native sync cell text store>";
pub(crate) const VEC_INT_STORE: &str = "<native sync cell vec int store>";
pub(crate) const VEC_BOOL_STORE: &str = "<native sync cell vec bool store>";
pub(crate) const VEC_LEN: &str = "<native sync cell vec len>";
pub(crate) const VEC_INT_GET: &str = "<native sync cell vec int get>";
pub(crate) const VEC_BOOL_GET: &str = "<native sync cell vec bool get>";
pub(crate) const VEC_DROP: &str = "<native sync cell vec drop>";

pub(crate) fn library_name(name: &str) -> String {
    format!("<native sync fn {name}>")
}
pub(crate) fn raw_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "sync_tid" | "current_thread_id" => TID,
        "sync_fail" => FAIL,
        "sync_load" => LOAD,
        "sync_store" => STORE,
        "sync_cas" => CAS,
        "sync_wait" => WAIT,
        "sync_text_load" => TEXT_LOAD,
        "sync_text_store" => TEXT_STORE,
        "sync_vec_int_store" => VEC_INT_STORE,
        "sync_vec_bool_store" => VEC_BOOL_STORE,
        "sync_vec_len" => VEC_LEN,
        "sync_vec_int_get" => VEC_INT_GET,
        "sync_vec_bool_get" => VEC_BOOL_GET,
        "sync_vec_drop" => VEC_DROP,
        "yield_now" => YIELD,
        "join" => JOIN,
        _ => return None,
    })
}
pub(crate) fn signature(
    name: &str,
) -> Option<(
    &'static [crate::native_ir::Scalar],
    crate::native_ir::Scalar,
)> {
    use crate::native_ir::Scalar::{Bool, Int, Str, Unit, VecBool, VecInt};
    Some(match name {
        JOIN | LOAD => (&[Int], Int),
        YIELD | FAIL => (&[], Unit),
        TID => (&[], Int),
        STORE | WAIT => (&[Int, Int], Unit),
        CAS => (&[Int, Int, Int], Bool),
        TEXT_LOAD => (&[Int], Str),
        TEXT_STORE => (&[Int, Str], Unit),
        VEC_INT_STORE => (&[Int, VecInt], Unit),
        VEC_BOOL_STORE => (&[Int, VecBool], Unit),
        VEC_LEN => (&[Int], Int),
        VEC_INT_GET => (&[Int, Int], Int),
        VEC_BOOL_GET => (&[Int, Int], Bool),
        VEC_DROP => (&[Int], Unit),
        _ if spawn_worker(name).is_some() => (&[Int], Int),
        _ if spawn_noarg(name).is_some() => (&[], Int),
        _ => return None,
    })
}

pub(crate) fn supported_import(kind: &ImportKind) -> bool {
    matches!(kind, ImportKind::Items(names) if !names.is_empty() && names.iter().all(|n| EXPORTS.contains(&n.as_str())))
}

pub(crate) fn spawn_worker(name: &str) -> Option<&str> {
    name.strip_prefix(SPAWN_PREFIX)?.strip_suffix('>')
}

pub(crate) fn spawn_noarg(name: &str) -> Option<&str> {
    name.strip_prefix(SPAWN_NOARG_PREFIX)?.strip_suffix('>')
}

pub(crate) fn arity(name: &str) -> Option<usize> {
    signature(name).map(|(params, _)| params.len())
}
