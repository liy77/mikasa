// Structured Docker/Podman CLI snapshots. Values are not fabricated when the
// CLI omits a metric. Human-formatted byte counts are rounded to nearest byte.
use serde_json::Value;

pub(crate) const UNAVAILABLE: i64 = -1;
const INVALID: i64 = -1;
const LIMIT: i64 = -9;
pub(crate) const STAT_FIELDS: usize = 9;
pub(crate) const INSPECT_FIELDS: usize = 9;

fn object(input: &str) -> Result<Value, i64> {
    if input.len() > 65536 {
        return Err(LIMIT);
    }
    let value: Value = serde_json::from_str(input).map_err(|_| INVALID)?;
    match value {
        Value::Object(_) => Ok(value),
        Value::Array(mut items) if items.len() == 1 && items[0].is_object() => Ok(items.remove(0)),
        _ => Err(INVALID),
    }
}
fn field<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| v.get(k))
}
fn text(v: Option<&Value>) -> Result<Option<&str>, i64> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let s = s.trim();
            if matches!(s, "" | "--" | "N/A" | "n/a") {
                Ok(None)
            } else {
                Ok(Some(s))
            }
        }
        _ => Err(INVALID),
    }
}
// decimal up to 18 digits and 12 fractional digits; no floats/NaN/exponents.
fn decimal_scaled(n: &str, scale: i128) -> Result<i64, i64> {
    let (whole, fraction) = n.split_once('.').unwrap_or((n, ""));
    if whole.is_empty()
        || whole.len() > 18
        || fraction.len() > 12
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || n.ends_with('.')
    {
        return Err(INVALID);
    }
    let divisor = 10_i128.pow(fraction.len() as u32);
    let w = whole.parse::<i128>().map_err(|_| INVALID)?;
    let f = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i128>().map_err(|_| INVALID)?
    };
    let scaled = w
        .checked_mul(scale)
        .and_then(|x| {
            f.checked_mul(scale)
                .and_then(|v| v.checked_add(divisor / 2))
                .and_then(|v| x.checked_add(v / divisor))
        })
        .ok_or(INVALID)?;
    i64::try_from(scaled).map_err(|_| INVALID)
}
fn bytes(s: &str) -> Result<i64, i64> {
    let s = s.trim();
    if matches!(s, "" | "--" | "N/A" | "n/a") {
        return Ok(UNAVAILABLE);
    }
    let cut = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .ok_or(INVALID)?;
    let (n, unit) = s.split_at(cut);
    let scale = match unit.trim() {
        "B" => 1,
        "kB" | "KB" => 1000,
        "MB" => 1000_i128.pow(2),
        "GB" => 1000_i128.pow(3),
        "TB" => 1000_i128.pow(4),
        "PB" => 1000_i128.pow(5),
        "EB" => 1000_i128.pow(6),
        "KiB" => 1024,
        "MiB" => 1024_i128.pow(2),
        "GiB" => 1024_i128.pow(3),
        "TiB" => 1024_i128.pow(4),
        "PiB" => 1024_i128.pow(5),
        "EiB" => 1024_i128.pow(6),
        _ => return Err(INVALID),
    };
    decimal_scaled(n, scale)
}
fn pair(v: Option<&Value>) -> Result<[i64; 2], i64> {
    let Some(s) = text(v)? else {
        return Ok([UNAVAILABLE; 2]);
    };
    if let Some((a, b)) = s.split_once('/') {
        Ok([bytes(a)?, bytes(b)?])
    } else {
        Ok([bytes(s)?, UNAVAILABLE])
    }
}
fn percent(v: Option<&Value>) -> Result<i64, i64> {
    let Some(s) = text(v)? else {
        return Ok(UNAVAILABLE);
    };
    decimal_scaled(s.strip_suffix('%').ok_or(INVALID)?.trim(), 1000)
}
fn count(v: Option<&Value>) -> Result<i64, i64> {
    if let Some(Value::Number(n)) = v {
        return n.as_i64().filter(|x| *x >= 0).ok_or(INVALID);
    }
    let Some(s) = text(v)? else {
        return Ok(UNAVAILABLE);
    };
    let n = s.parse::<i64>().map_err(|_| INVALID)?;
    if n < 0 {
        Err(INVALID)
    } else {
        Ok(n)
    }
}
pub(crate) fn stats(input: &str) -> Result<[i64; STAT_FIELDS], i64> {
    let v = object(input)?;
    let mem = field(&v, &["MemUsage", "mem_usage"]);
    let cpu = field(&v, &["CPUPerc", "cpu_percent"]);
    let pids = field(&v, &["PIDs", "pids"]);
    if mem.is_none() && cpu.is_none() && pids.is_none() {
        return Err(INVALID);
    }
    let [used, limit] = pair(mem)?;
    let [rx, tx] = pair(field(&v, &["NetIO", "net_io", "netio"]))?;
    let [read, write] = pair(field(&v, &["BlockIO", "block_io", "blocki", "blockio"]))?;
    Ok([
        used,
        limit,
        percent(cpu)?,
        percent(field(&v, &["MemPerc", "mem_percent"]))?,
        count(pids)?,
        rx,
        tx,
        read,
        write,
    ])
}
fn signed(v: Option<&Value>) -> Result<i64, i64> {
    match v {
        None | Some(Value::Null) => Ok(UNAVAILABLE),
        Some(Value::Number(n)) => n.as_i64().ok_or(INVALID),
        _ => Err(INVALID),
    }
}
fn nonnegative(v: Option<&Value>) -> Result<i64, i64> {
    let n = signed(v)?;
    if n < UNAVAILABLE {
        Err(INVALID)
    } else {
        Ok(n)
    }
}
// Actual -1 from the engine is unlimited. Distinguish omission with -2.
fn configured_limit(v: Option<&Value>) -> Result<i64, i64> {
    match v {
        None | Some(Value::Null) => Ok(-2),
        Some(Value::Number(n)) => n.as_i64().filter(|n| *n >= -1).ok_or(INVALID),
        _ => Err(INVALID),
    }
}
pub(crate) fn inspect(input: &str) -> Result<[i64; INSPECT_FIELDS], i64> {
    let v = object(input)?;
    let h = v
        .get("HostConfig")
        .filter(|v| v.is_object())
        .ok_or(INVALID)?;
    let s = v.get("State").filter(|v| v.is_object()).ok_or(INVALID)?;
    let memory = nonnegative(h.get("Memory"))?;
    let swap = configured_limit(h.get("MemorySwap"))?;
    let pids = configured_limit(h.get("PidsLimit"))?;
    let nano = nonnegative(h.get("NanoCpus"))?;
    let quota = signed(h.get("CpuQuota"))?;
    let period = nonnegative(h.get("CpuPeriod"))?;
    let cpus = if nano > 0 {
        nano / 1_000_000
    } else if quota > 0 && period > 0 {
        i64::try_from(i128::from(quota) * 1000 / i128::from(period)).map_err(|_| INVALID)?
    } else if nano == 0 || quota == 0 || (quota == -1 && h.get("CpuQuota").is_some()) {
        0
    } else {
        UNAVAILABLE
    };
    let running = match s.get("Running") {
        Some(Value::Bool(v)) => i64::from(*v),
        None | Some(Value::Null) => UNAVAILABLE,
        _ => return Err(INVALID),
    };
    let state_pid = nonnegative(s.get("Pid"))?;
    let exit = nonnegative(s.get("ExitCode"))?;
    let restart = h.get("RestartPolicy");
    let mode = match restart.and_then(|p| p.get("Name")).and_then(Value::as_str) {
        Some("no" | "never" | "") => 0,
        Some("on-failure") => 1,
        Some("always") => 2,
        Some("unless-stopped") => 3,
        _ => UNAVAILABLE,
    };
    let retries = nonnegative(restart.and_then(|p| p.get("MaximumRetryCount")))?;
    Ok([
        memory, swap, cpus, pids, running, state_pid, exit, mode, retries,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn docker_podman_stats() {
        assert_eq!(stats(r#"{"MemUsage":"2.5MiB / 1GiB","CPUPerc":"120.25%","PIDs":"7","MemPerc":"0.25%","NetIO":"1.2kB / 0B","BlockIO":"0B / 1MB"}"#).unwrap(),[2621440,1073741824,120250,250,7,1200,0,0,1000000]);
        assert_eq!(stats(r#"[{"mem_usage":"3.092 MB / 16.7 GB","cpu_percent":"--","pids":"2","mem_percent":"0.02%","netio":"-- / --","blocki":"-- / --"}]"#).unwrap(),[3092000,16700000000,-1,20,2,-1,-1,-1,-1]);
        assert_eq!(stats(r#"[{"mem_usage":"3.092 MB / 16.7 GB","cpu_percent":"--","pids":"2","mem_percent":"0.02%","net_io":"1.2kB / 3kB","block_io":"4kB / 2MB"}]"#).unwrap(),[3092000,16700000000,-1,20,2,1200,3000,4000,2000000]);
        assert_eq!(
            stats(r#"{"MemUsage":"0B / 0B","CPUPerc":"0.0%","PIDs":0}"#).unwrap()[0..5],
            [0, 0, 0, -1, 0]
        );
        for bad in [
            "{}",
            "[]",
            "[{},{}]",
            r#"{"MemUsage":"1ZB / 2B"}"#,
            r#"{"MemUsage":"999999999999999999EiB / 0B"}"#,
            r#"{"CPUPerc":"NaN%"}"#,
        ] {
            assert!(stats(bad).is_err(), "{bad}")
        }
    }
    #[test]
    fn inspect_config() {
        assert_eq!(inspect(r#"[{"HostConfig":{"Memory":268435456,"MemorySwap":536870912,"NanoCpus":500000000,"PidsLimit":32,"RestartPolicy":{"Name":"on-failure","MaximumRetryCount":2}},"State":{"Running":true,"Pid":123,"ExitCode":0}}]"#).unwrap(),[268435456,536870912,500,32,1,123,0,1,2]);
        assert_eq!(inspect(r#"[{"HostConfig":{"CpuQuota":25000,"CpuPeriod":100000,"PidsLimit":-1},"State":{"Running":false}}]"#).unwrap(),[-1,-2,250,-1,0,-1,-1,-1,-1]);
        assert!(inspect(r#"{"State":{}}"#).is_err());
        assert_eq!(inspect(r#"{"HostConfig":{},"State":{}}"#).unwrap()[3], -2);
    }
}
