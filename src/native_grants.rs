//! Authority that only the command line of `mikasa build` and `mikasa run`
//! grants. Project files and sources cannot select any of it.
use astra_vm::native_rust_import::Missing;
use clap::{Arg, ArgAction, ArgMatches};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

const TRUST: &str = "trust";
const PQC: &str = "allow-ml-kem768";
const HTTP: &str = "guarded-http";
const ORIGIN: &str = "allow-http-origin";
const IP: &str = "http-connect-ip";

fn switch(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .action(ArgAction::SetTrue)
        .help(help)
}

fn trust() -> Arg {
    switch(
        TRUST,
        "Prepare missing Rust and Cargo adapters of this native build or run; their code and build scripts run with your privileges",
    )
    .conflicts_with_all([PQC, HTTP])
}

fn pqc() -> Arg {
    switch(
        PQC,
        "Authorize the closed hosted ML-KEM-768 profile for @pqc",
    )
    .conflicts_with(HTTP)
}

pub(crate) fn build_flags() -> [Arg; 3] {
    [
        trust(),
        pqc(),
        switch(
            HTTP,
            "Build the closed hosted worker of an @http_guarded program; it carries no grant",
        ),
    ]
}

pub(crate) fn run_flags() -> [Arg; 5] {
    [
        trust(),
        pqc(),
        switch(
            HTTP,
            "Run the closed hosted @http_guarded profile; requests are denied without --allow-http-origin",
        ),
        Arg::new(ORIGIN)
            .long(ORIGIN)
            .value_name("ORIGIN")
            .conflicts_with_all([TRUST, PQC])
            .help("Grant one HTTP origin to the closed hosted @http_guarded profile"),
        Arg::new(IP)
            .long(IP)
            .value_name("IP")
            .requires(ORIGIN)
            .value_parser(clap::value_parser!(IpAddr))
            .help("Address pinned to the hostname of --allow-http-origin"),
    ]
}

fn on(args: &ArgMatches, name: &str) -> bool {
    args.try_get_one::<bool>(name)
        .ok()
        .flatten()
        .copied()
        .unwrap_or(false)
}

#[derive(Debug, PartialEq)]
pub(crate) enum Grant {
    Trust,
    Pqc,
    Http {
        origin: Option<String>,
        ip: Option<IpAddr>,
    },
}

impl Grant {
    pub(crate) fn of(args: &ArgMatches) -> Option<Self> {
        let origin = args.try_get_one::<String>(ORIGIN).ok().flatten().cloned();
        if on(args, TRUST) {
            Some(Self::Trust)
        } else if on(args, PQC) {
            Some(Self::Pqc)
        } else if on(args, HTTP) || origin.is_some() {
            Some(Self::Http {
                origin,
                ip: args.try_get_one::<IpAddr>(IP).ok().flatten().copied(),
            })
        } else {
            None
        }
    }

    /// Builds the image of a closed profile.
    pub(crate) fn build(
        &self,
        input: &Path,
        output: Option<&Path>,
        target: Option<&str>,
        directory: &Path,
        max_bytes: Option<u64>,
    ) -> Result<PathBuf, String> {
        astra_vm::native_cli::build_closed(input, output, target, Some(directory), max_bytes, |t| {
            match self {
                Self::Pqc => astra_vm::hosted_pqc::build(input, true, t),
                Self::Http { .. } => crate::mikasa_guarded_rust::build_aot(input, t)
                    .map_err(|e| format!("@http_guarded: {e}")),
                Self::Trust => Err("--trust does not select a closed profile".into()),
            }
        })
    }

    /// Runs a closed profile with its broker.
    pub(crate) fn run(self, input: &Path, wsl: bool) -> Result<i32, String> {
        match self {
            Self::Pqc => astra_vm::hosted_pqc::run(input, true, wsl, false).map(|()| 0),
            Self::Http { origin, ip } => guarded(input.to_path_buf(), origin, ip, wsl),
            Self::Trust => Err("--trust does not select a closed profile".into()),
        }
    }
}

#[cfg(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
))]
fn guarded(
    input: PathBuf,
    origin: Option<String>,
    ip: Option<IpAddr>,
    wsl: bool,
) -> Result<i32, String> {
    Ok(crate::mikasa_guarded_rust::run_aot(input, origin, ip, wsl))
}

#[cfg(not(all(
    any(target_os = "linux", target_os = "windows"),
    target_arch = "x86_64"
)))]
fn guarded(_: PathBuf, _: Option<String>, _: Option<IpAddr>, _: bool) -> Result<i32, String> {
    Err("hosted @http_guarded requires Windows or Linux x86-64".into())
}

/// Prepares every adapter `input` needs. Returns whether it uses any.
pub(crate) fn prepare(input: &Path, target: Option<&str>) -> Result<bool, String> {
    let host = if cfg!(windows) { "windows" } else { "linux" };
    if target.is_some_and(|t| t != host && t != format!("{host}-x86_64")) {
        return Err("--trust prepares adapters for this host only".into());
    }
    let mut done: Vec<Missing> = Vec::new();
    loop {
        let (missing, used) = astra_vm::native_cli::missing_adapter(input, target)?;
        let Some(missing) = missing else {
            return Ok(used);
        };
        if done.contains(&missing) || done.len() >= 64 {
            return Err(format!("could not prepare the adapter {missing:?}"));
        }
        let wrapper = match &missing {
            Missing::Rust { project, input } => {
                crate::cargo_native_adapter::fetch_locked(input)?;
                crate::cargo_native_adapter::bind_rust(project, input, true)?
            }
            Missing::Cargo { project, alias } => {
                crate::cargo_native_adapter::bind_beside(project, alias)?
            }
        };
        eprintln!("Prepared native adapter: {}", wrapper.display());
        done.push(missing);
    }
}
