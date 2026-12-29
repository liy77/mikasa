// Shared container CLI plan. This module only validates data and builds argv;
// it cannot execute an engine, access files, start containers or grant OS access.
use serde::Deserialize;
use std::collections::BTreeMap;

pub(crate) const INVALID: i64 = -1;
pub(crate) const BAD_HANDLE: i64 = -7;
pub(crate) const LIMIT: i64 = -9;
pub(crate) const MAX_MANIFEST: usize = 65_536;
const MAX_VALUE: usize = 4096;
const MAX_ARGS: usize = 128;
const MAX_MOUNTS: usize = 32;
const MAX_PORTS: usize = 16;
const EXEC_TMP: &str = "/var/tmp/exec";

#[derive(Clone, Debug)]
pub(crate) struct Spec {
    image: String,
    name: String,
    memory_mib: i64,
    cpu_milli: i64,
    pids: i64,
    uid: i64,
    gid: i64,
    tmp_mib: i64,
    network: String,
    pull: String,
    detached: bool,
    auto_remove: bool,
    env: BTreeMap<String, String>,
    mounts: BTreeMap<String, Mount>,
    args: Vec<String>,
    ports: BTreeMap<i64, i64>,
    restart: String,
    exec_tmp_mib: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Port {
    host: i64,
    container: i64,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Mount {
    kind: String,
    source: String,
    target: String,
    read_only: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSpec {
    image: String,
    name: String,
    memory_mib: Option<i64>,
    cpu_milli: Option<i64>,
    pids: Option<i64>,
    uid: Option<i64>,
    gid: Option<i64>,
    tmp_mib: Option<i64>,
    network: Option<String>,
    pull: Option<String>,
    detached: Option<bool>,
    auto_remove: Option<bool>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    mounts: Vec<Mount>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    ports: Vec<Port>,
    restart: Option<String>,
    exec_tmp_mib: Option<i64>,
}
fn simple_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}
fn image_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 1024
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value.bytes().all(|b| {
            b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':' | b'/' | b'@')
        })
}
fn safe_text(value: &str) -> bool {
    value.len() <= MAX_VALUE && !value.contains('\0')
}
fn env_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && (value.as_bytes()[0].is_ascii_alphabetic() || value.as_bytes()[0] == b'_')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
}
fn mount_text(value: &str) -> bool {
    !value.is_empty()
        && safe_text(value)
        && !value
            .chars()
            .any(|c| c.is_control() || matches!(c, ',' | '"' | '='))
}
fn clean_absolute_posix(value: &str) -> bool {
    value.starts_with('/')
        && value.len() > 1
        && value[1..]
            .split('/')
            .all(|c| !c.is_empty() && c != "." && c != "..")
}
fn protected_path(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    ["/proc", "/sys", "/dev", "/run", "/var/run"]
        .iter()
        .any(|p| lower == *p || lower.starts_with(&format!("{p}/")))
        || lower.ends_with("/docker.sock")
        || lower.ends_with("/podman.sock")
}
fn host_path(value: &str) -> bool {
    if !mount_text(value) || value.contains('\\') {
        return false;
    }
    if clean_absolute_posix(value) {
        return !protected_path(value);
    }
    let b = value.as_bytes();
    // Docker Desktop may receive absolute drive paths using forward slashes.
    b.len() > 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && b[2] == b'/'
        && clean_absolute_posix(&value[2..])
        && !protected_path(&value[2..])
}
fn target_path(value: &str) -> bool {
    mount_text(value) && clean_absolute_posix(value) && !protected_path(value)
}
fn overlaps(a: &str, b: &str) -> bool {
    a == b || a.starts_with(&format!("{b}/")) || b.starts_with(&format!("{a}/"))
}

impl Spec {
    pub(crate) fn new(image: &str, name: &str) -> Result<Self, i64> {
        if !image_name(image) || !simple_name(name) {
            return Err(INVALID);
        }
        Ok(Self {
            image: image.into(),
            name: name.into(),
            memory_mib: 256,
            cpu_milli: 1000,
            pids: 128,
            uid: 65532,
            gid: 65532,
            tmp_mib: 16,
            network: "none".into(),
            pull: "never".into(),
            detached: false,
            auto_remove: false,
            env: BTreeMap::new(),
            mounts: BTreeMap::new(),
            args: Vec::new(),
            ports: BTreeMap::new(),
            restart: String::new(),
            exec_tmp_mib: 0,
        })
    }
    pub(crate) fn from_json(text: &str) -> Result<Self, i64> {
        if text.len() > MAX_MANIFEST {
            return Err(LIMIT);
        }
        let raw: RawSpec = serde_json::from_str(text).map_err(|_| INVALID)?;
        let mut spec = Self::new(&raw.image, &raw.name)?;
        // Validate resource sizes together; explicit tmp size can be below default.
        if let Some(v) = raw.memory_mib {
            spec.memory_mib = v;
        }
        if let Some(v) = raw.tmp_mib {
            spec.tmp_mib = v;
        }
        spec.validate_resources()?;
        if let Some(v) = raw.cpu_milli {
            spec.number(1, v, 0)?;
        }
        if let Some(v) = raw.pids {
            spec.number(3, v, 0)?;
        }
        if raw.uid.is_some() || raw.gid.is_some() {
            spec.number(4, raw.uid.unwrap_or(65532), raw.gid.unwrap_or(65532))?;
        }
        if let Some(v) = raw.network {
            spec.text(0, &v)?;
        }
        if let Some(v) = raw.pull {
            spec.text(1, &v)?;
        }
        if let Some(v) = raw.detached {
            spec.number(5, i64::from(v), 0)?;
        }
        if let Some(v) = raw.auto_remove {
            spec.number(6, i64::from(v), 0)?;
        }
        for (k, v) in raw.env {
            spec.pair(0, &k, &v)?;
        }
        for m in raw.mounts {
            let field = match (m.kind.as_str(), m.read_only) {
                ("bind", true) => 1,
                ("bind", false) => 2,
                ("volume", true) => 3,
                ("volume", false) => 4,
                _ => return Err(INVALID),
            };
            spec.pair(field, &m.source, &m.target)?;
        }
        for arg in raw.args {
            spec.text(2, &arg)?;
        }
        for p in raw.ports {
            spec.number(7, p.host, p.container)?;
        }
        if let Some(v) = raw.restart {
            spec.text(3, &v)?;
        }
        if let Some(v) = raw.exec_tmp_mib {
            spec.number(8, v, 0)?;
        }
        spec.argv()?;
        Ok(spec)
    }
    fn validate_resources(&self) -> Result<(), i64> {
        if !(16..=1_048_576).contains(&self.memory_mib)
            || !(0..=4096).contains(&self.tmp_mib)
            || self.tmp_mib > self.memory_mib
        {
            return Err(INVALID);
        }
        Ok(())
    }
    pub(crate) fn number(&mut self, field: i64, a: i64, b: i64) -> Result<(), i64> {
        if field != 4 && field != 7 && b != 0 {
            return Err(INVALID);
        }
        match field {
            0 if (16..=1_048_576).contains(&a) && a >= self.tmp_mib => self.memory_mib = a,
            1 if (100..=64_000).contains(&a) => self.cpu_milli = a,
            2 if (0..=4096).contains(&a) && a <= self.memory_mib => {
                if a > 0 && self.mounts.keys().any(|target| overlaps(target, "/tmp")) {
                    return Err(INVALID);
                }
                self.tmp_mib = a;
            }
            3 if (16..=4096).contains(&a) => self.pids = a,
            4 if (1..=i64::from(i32::MAX)).contains(&a)
                && (1..=i64::from(i32::MAX)).contains(&b) =>
            {
                self.uid = a;
                self.gid = b;
            }
            5 if a == 0 || a == 1 => self.detached = a == 1,
            6 if a == 0 || a == 1 => self.auto_remove = a == 1,
            8 if (0..=4096).contains(&a) && a <= self.memory_mib => {
                if a > 0 && self.mounts.keys().any(|target| overlaps(target, EXEC_TMP)) {
                    return Err(INVALID);
                }
                self.exec_tmp_mib = a;
            }
            7 if (1..=65535).contains(&a) && (1..=65535).contains(&b) => {
                if self.ports.contains_key(&a) {
                    return Err(INVALID);
                }
                if self.ports.len() >= MAX_PORTS {
                    return Err(LIMIT);
                }
                self.ports.insert(a, b);
            }
            _ => return Err(INVALID),
        }
        Ok(())
    }
    pub(crate) fn text(&mut self, field: i64, text: &str) -> Result<(), i64> {
        match field {
            0 if simple_name(text) && !matches!(text, "host" | "container") => {
                self.network = text.into()
            }
            1 if matches!(text, "never" | "missing" | "always") => self.pull = text.into(),
            2 if safe_text(text) => {
                if self.args.len() >= MAX_ARGS {
                    return Err(LIMIT);
                }
                self.args.push(text.into());
            }
            3 if matches!(text, "no" | "always" | "unless-stopped" | "on-failure") => {
                self.restart = text.into()
            }
            _ => return Err(INVALID),
        }
        self.check_budget()
    }
    pub(crate) fn pair(&mut self, field: i64, first: &str, second: &str) -> Result<(), i64> {
        match field {
            0 if env_name(first) && safe_text(second) => {
                if self.env.len() >= MAX_ARGS && !self.env.contains_key(first) {
                    return Err(LIMIT);
                }
                self.env.insert(first.into(), second.into());
            }
            1..=4 if target_path(second) => {
                let bind = field <= 2;
                if !(if bind {
                    host_path(first)
                } else {
                    simple_name(first)
                }) {
                    return Err(INVALID);
                }
                if self.mounts.len() >= MAX_MOUNTS {
                    return Err(LIMIT);
                }
                if self.mounts.keys().any(|target| overlaps(target, second))
                    || (self.tmp_mib > 0 && overlaps(second, "/tmp"))
                    || (self.exec_tmp_mib > 0 && overlaps(second, EXEC_TMP))
                {
                    return Err(INVALID);
                }
                self.mounts.insert(
                    second.into(),
                    Mount {
                        kind: if bind { "bind" } else { "volume" }.into(),
                        source: first.into(),
                        target: second.into(),
                        read_only: field == 1 || field == 3,
                    },
                );
            }
            _ => return Err(INVALID),
        }
        self.check_budget()
    }
    fn check_budget(&self) -> Result<(), i64> {
        // Fixed flags and numeric values fit comfortably inside 2048 bytes;
        // reserve engine path, image/name and exact manifest terminators.
        let payload = self
            .env
            .iter()
            .map(|(k, v)| k.len() + v.len() + 10)
            .sum::<usize>()
            + self
                .mounts
                .values()
                .map(|m| m.source.len() + m.target.len() + 64)
                .sum::<usize>()
            + self.args.iter().map(|a| a.len() + 1).sum::<usize>();
        if payload > MAX_MANIFEST - 4097 - 2048 - self.image.len() - self.name.len() {
            Err(LIMIT)
        } else {
            Ok(())
        }
    }
    pub(crate) fn argv(&self) -> Result<Vec<String>, i64> {
        // Engines cannot publish ports without a network or restart removed containers.
        if (!self.ports.is_empty() && self.network == "none")
            || (self.auto_remove && !matches!(self.restart.as_str(), "" | "no"))
        {
            return Err(INVALID);
        }
        let mut args: Vec<String> = vec![
            "run".into(),
            "--name".into(),
            self.name.clone(),
            "--pull".into(),
            self.pull.clone(),
            "--network".into(),
            self.network.clone(),
            "--read-only".into(),
            "--cap-drop=ALL".into(),
            "--security-opt=no-new-privileges".into(),
            "--user".into(),
            format!("{}:{}", self.uid, self.gid),
            "--memory".into(),
            format!("{}m", self.memory_mib),
            "--memory-swap".into(),
            format!("{}m", self.memory_mib),
            "--cpus".into(),
            format!("{}.{:03}", self.cpu_milli / 1000, self.cpu_milli % 1000),
            "--pids-limit".into(),
            self.pids.to_string(),
        ];
        if self.tmp_mib > 0 {
            args.push("--tmpfs".into());
            args.push(format!(
                "/tmp:rw,nosuid,noexec,nodev,size={}m,mode=1777",
                self.tmp_mib
            ));
        }
        if self.exec_tmp_mib > 0 {
            if self.exec_tmp_mib > self.memory_mib {
                return Err(INVALID);
            }
            args.extend([
                "--tmpfs".into(),
                format!(
                    "{EXEC_TMP}:rw,exec,nosuid,nodev,size={}m,mode=0700,uid={},gid={}",
                    self.exec_tmp_mib, self.uid, self.gid
                ),
            ]);
        }
        if self.detached {
            args.push("--detach".into());
        }
        if self.auto_remove {
            args.push("--rm".into());
        }
        if !self.restart.is_empty() {
            args.extend(["--restart".into(), self.restart.clone()]);
        }
        for (host, container) in &self.ports {
            args.extend([
                "--publish".into(),
                format!("127.0.0.1:{host}:{container}/tcp"),
            ]);
        }
        for (k, v) in &self.env {
            args.extend(["--env".into(), format!("{k}={v}")]);
        }
        for m in self.mounts.values() {
            let mode = if m.read_only { ",readonly" } else { "" };
            args.extend([
                "--mount".into(),
                format!(
                    "type={},source={},target={}{}",
                    m.kind, m.source, m.target, mode
                ),
            ]);
        }
        args.extend(["--".into(), self.image.clone()]);
        args.extend(self.args.iter().cloned());
        let size = args
            .iter()
            .map(|arg| arg.len() + 1)
            .sum::<usize>()
            .saturating_sub(1);
        // Reserve the engine's maximum 4096-byte executable + separator.
        if size > MAX_MANIFEST - 4097 {
            return Err(LIMIT);
        }
        Ok(args)
    }
}

#[derive(Debug)]
pub(crate) struct Plan {
    spec: Spec,
    status: i64,
}
impl Plan {
    pub(crate) fn new(spec: Spec) -> Self {
        Self { spec, status: 0 }
    }
    pub(crate) fn status(&self) -> i64 {
        self.status
    }
    fn update(&mut self, op: impl FnOnce(&mut Spec) -> Result<(), i64>) -> i64 {
        if self.status < 0 {
            return self.status;
        }
        if let Err(code) = op(&mut self.spec) {
            self.status = code;
        }
        self.status
    }
    pub(crate) fn number(&mut self, field: i64, a: i64, b: i64) -> i64 {
        self.update(|spec| spec.number(field, a, b))
    }
    pub(crate) fn text(&mut self, field: i64, text: &str) -> i64 {
        self.update(|spec| spec.text(field, text))
    }
    pub(crate) fn pair(&mut self, field: i64, a: &str, b: &str) -> i64 {
        self.update(|spec| spec.pair(field, a, b))
    }
    pub(crate) fn poison(&mut self, code: i64) -> i64 {
        if self.status == 0 {
            self.status = code;
        }
        self.status
    }
    pub(crate) fn argv(&self) -> Result<Vec<String>, i64> {
        if self.status < 0 {
            Err(self.status)
        } else {
            self.spec.argv()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn secure_default_and_explicit_flags() {
        let mut p = Plan::new(Spec::new("busybox:1.36", "demo").unwrap());
        assert_eq!(p.text(0, "bridge"), 0);
        assert_eq!(p.number(1, 500, 0), 0);
        assert_eq!(p.pair(0, "SAMPLE", "a b"), 0);
        assert_eq!(p.pair(1, "/tmp/source", "/data"), 0);
        assert_eq!(p.text(2, "--privileged"), 0);
        let a = p.argv().unwrap();
        assert!(a.contains(&"--read-only".into()));
        assert!(a.contains(&"--cap-drop=ALL".into()));
        assert!(
            a.contains(&"no-new-privileges".into())
                || a.contains(&"--security-opt=no-new-privileges".into())
        );
        assert!(a.contains(&"0.500".into()));
        assert!(a.contains(&"type=bind,source=/tmp/source,target=/data,readonly".into()));
        assert_eq!(&a[a.len() - 3..], &["--", "busybox:1.36", "--privileged"]);
    }
    #[test]
    fn publishes_loopback_ports_and_restart_policy() {
        let spec = Spec::from_json(
            r#"{"image":"alpine","name":"web","network":"bridge","restart":"unless-stopped",
                "ports":[{"host":8080,"container":80}]}"#,
        )
        .unwrap();
        let a = spec.argv().unwrap();
        assert!(a
            .windows(2)
            .any(|w| w == ["--publish", "127.0.0.1:8080:80/tcp"]));
        assert!(a.windows(2).any(|w| w == ["--restart", "unless-stopped"]));

        let mut p = Plan::new(Spec::new("alpine", "web").unwrap());
        assert_eq!(p.number(7, 8080, 80), 0);
        assert_eq!(p.argv(), Err(INVALID));
        assert_eq!(p.text(0, "bridge"), 0);
        assert!(p.argv().is_ok());
        assert_eq!(p.number(7, 8080, 81), INVALID);
        for (host, container) in [(0, 80), (80, 0), (65536, 80), (80, 65536)] {
            let mut p = Plan::new(Spec::new("alpine", "web").unwrap());
            assert_eq!(p.number(7, host, container), INVALID);
        }
        let mut p = Plan::new(Spec::new("alpine", "web").unwrap());
        assert_eq!(p.text(3, "--privileged"), INVALID);
        assert!(Spec::from_json(
            r#"{"image":"alpine","name":"web","auto_remove":true,"restart":"always"}"#
        )
        .is_err());
    }
    #[test]
    fn executable_scratch_is_private_to_the_container_user() {
        let mut p = Plan::new(Spec::new("alpine", "web").unwrap());
        assert!(!p.argv().unwrap().iter().any(|a| a.starts_with(EXEC_TMP)));
        assert_eq!(p.number(8, 32, 0), 0);
        assert!(p.argv().unwrap().contains(
            &"/var/tmp/exec:rw,exec,nosuid,nodev,size=32m,mode=0700,uid=65532,gid=65532".into()
        ));
        assert_eq!(p.pair(4, "data", "/var/tmp"), INVALID);
        assert!(Spec::from_json(r#"{"image":"alpine","name":"web","exec_tmp_mib":512}"#).is_err());
    }
    #[test]
    fn refuses_unsafe_or_ambiguous_parameters_and_poisoned_plans() {
        for bad in ["host", "container:other", "--privileged"] {
            let mut p = Plan::new(Spec::new("alpine:3.20", "test").unwrap());
            assert_eq!(p.text(0, bad), INVALID);
            assert_eq!(p.argv(), Err(INVALID));
        }
        for source in [
            "/",
            "/var/run/docker.sock",
            "/tmp/data,readonly",
            "relative",
        ] {
            let mut p = Plan::new(Spec::new("alpine:3.20", "test").unwrap());
            assert_eq!(p.pair(1, source, "/data"), INVALID, "{source}");
        }
        let mut p = Plan::new(Spec::new("alpine:3.20", "test").unwrap());
        assert_eq!(p.pair(0, "X", "\0"), INVALID);
        assert_eq!(p.number(0, 128, 0), INVALID);
        assert!(Spec::from_json(r#"{"image":"alpine","name":"test","privileged":true}"#).is_err());
    }
}
