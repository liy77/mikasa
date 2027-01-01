//! Native host tools. These commands walk the filesystem directly; they
//! neither interpret Mikasa nor dispatch to another executable.
#![forbid(unsafe_code)]

use clap::{Args, ValueEnum};
use std::{
    ffi::OsStr,
    fs::{self, DirEntry, FileType, Metadata, ReadDir},
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Clone, Copy, ValueEnum)]
enum Selection {
    File,
    Dir,
    Both,
}

#[derive(Args)]
pub struct Fd {
    /// Literal name substring (default: all names).
    #[arg(default_value = "")]
    pattern: String,
    /// Files or directories to search (default: current directory).
    #[arg(value_name = "PATH", default_value = ".")]
    paths: Vec<PathBuf>,
    /// Include dot-prefixed entries.
    #[arg(short = 'H', long)]
    hidden: bool,
    /// Skip files and directories with this name; repeat for more than one.
    #[arg(long, value_name = "NAME")]
    exclude: Vec<String>,
    /// Compare names using Unicode lowercase (ASCII folding for non-UTF-8 names).
    #[arg(short = 'i', long)]
    ignore_case: bool,
    /// Keep names with this extension, ignoring ASCII case; repeat for more than one.
    #[arg(short = 'e', long = "extension", value_name = "EXT")]
    extensions: Vec<String>,
    /// Select regular files, directories, or both.
    #[arg(short = 't', long = "type", value_enum, default_value = "file")]
    selection: Selection,
    /// Limit descent; zero visits only the explicit starting path.
    #[arg(long)]
    max_depth: Option<usize>,
    /// Terminate paths with NUL instead of LF.
    #[arg(short = '0', long)]
    print0: bool,
}

#[derive(Args)]
pub struct Du {
    /// Files or directories to measure (default: current directory).
    #[arg(value_name = "PATH", default_value = ".")]
    paths: Vec<PathBuf>,
    /// Count actual blocks for regular files instead of logical bytes (Unix).
    #[arg(long)]
    allocated: bool,
    /// Count each hard-link path instead of deduplicating inodes (Unix).
    #[arg(short = 'l', long)]
    count_links: bool,
    /// Terminate records with NUL instead of LF.
    #[arg(short = '0', long)]
    print0: bool,
}

// A directory walk already has file types from readdir/FindFirstFile on
// common filesystems. Only the explicit root needs a fresh metadata call;
// DU asks for full file metadata lazily. FD never stats every child.
// Windows DirEntry contains a large inline find-data record. Keep it inline
// to avoid an extra allocation for every visited path.
#[cfg_attr(windows, allow(clippy::large_enum_variant))]
enum MetadataSource {
    Root(Metadata),
    Entry(DirEntry),
}

struct TreeNode {
    path: PathBuf,
    kind: FileType,
    depth: usize,
    source: MetadataSource,
}

impl TreeNode {
    fn metadata(&self) -> io::Result<Metadata> {
        match &self.source {
            MetadataSource::Root(metadata) => Ok(metadata.clone()),
            MetadataSource::Entry(entry) => entry.metadata().map_err(|e| annotate(e, &self.path)),
        }
    }
}

struct TreeWalk {
    start: Option<PathBuf>,
    // A DFS retains one iterator per ancestor, not a list of all entries.
    parents: Vec<ReadDir>,
    pending_child: Option<PathBuf>,
    hidden: bool,
    max_depth: usize,
    exclude: Vec<String>,
}

impl TreeWalk {
    fn new(root: PathBuf, hidden: bool, max_depth: usize) -> Self {
        Self {
            start: Some(root),
            parents: Vec::new(),
            pending_child: None,
            hidden,
            max_depth,
            exclude: Vec::new(),
        }
    }

    fn visit(&mut self, node: TreeNode) -> TreeNode {
        if node.kind.is_dir() && node.depth < self.max_depth {
            self.pending_child = Some(node.path.clone());
        }
        node
    }

    fn visit_root(&mut self, path: PathBuf) -> io::Result<TreeNode> {
        let metadata = fs::symlink_metadata(&path).map_err(|e| annotate(e, &path))?;
        Ok(self.visit(TreeNode {
            path,
            kind: metadata.file_type(),
            depth: 0,
            source: MetadataSource::Root(metadata),
        }))
    }

    fn visit_child(&mut self, entry: DirEntry, depth: usize) -> io::Result<TreeNode> {
        let path = entry.path();
        let kind = entry.file_type().map_err(|e| annotate(e, &path))?;
        Ok(self.visit(TreeNode {
            path,
            kind,
            depth,
            source: MetadataSource::Entry(entry),
        }))
    }
}

impl Iterator for TreeWalk {
    type Item = io::Result<TreeNode>;
    fn next(&mut self) -> Option<Self::Item> {
        if let Some(root) = self.start.take() {
            return Some(self.visit_root(root));
        }
        if let Some(dir) = self.pending_child.take() {
            match fs::read_dir(&dir) {
                Ok(children) => self.parents.push(children),
                Err(e) => return Some(Err(annotate(e, &dir))),
            }
        }
        loop {
            let depth = self.parents.len();
            if let Some(entry) = self.parents.last_mut()?.next() {
                match entry {
                    Ok(entry) => {
                        if !self.hidden && entry.file_name().as_encoded_bytes().starts_with(b".") {
                            continue;
                        }
                        if !self.exclude.is_empty() {
                            let name = entry.file_name();
                            if self.exclude.iter().any(|skip| name == skip.as_str()) {
                                continue;
                            }
                        }
                        return Some(self.visit_child(entry, depth));
                    }
                    Err(e) => return Some(Err(e)),
                }
            }
            self.parents.pop();
        }
    }
}
fn annotate(error: io::Error, path: &Path) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn matches(name: &OsStr, needle: &str, folded: Option<&str>) -> bool {
    if needle.is_empty() {
        return true;
    }
    if let Some(folded) = folded {
        if let Some(name) = name.to_str() {
            if name.is_ascii() {
                return name
                    .as_bytes()
                    .windows(folded.len())
                    .any(|window| window.eq_ignore_ascii_case(folded.as_bytes()));
            }
            return name.to_lowercase().contains(folded);
        }
        return name
            .as_encoded_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()));
    }
    if let Some(name) = name.to_str() {
        return name.contains(needle);
    }
    name.as_encoded_bytes()
        .windows(needle.len())
        .any(|window| window == needle.as_bytes())
}

/// `-e tar.gz` and `-e .gz` match the end of the name; a bare `.gz` file has no extension.
fn has_extension(name: &OsStr, extensions: &[String]) -> bool {
    if extensions.is_empty() {
        return true;
    }
    let name = name.as_encoded_bytes();
    extensions.iter().any(|extension| {
        let extension = extension.strip_prefix('.').unwrap_or(extension).as_bytes();
        name.len() > extension.len() + 1 && {
            let (stem, end) = name.split_at(name.len() - extension.len());
            stem.ends_with(b".") && end.eq_ignore_ascii_case(extension)
        }
    })
}

fn write_path(out: &mut impl Write, path: &Path, print0: bool) -> io::Result<()> {
    #[cfg(unix)]
    let bytes = {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes()
    };
    #[cfg(not(unix))]
    let bytes = path
        .to_str()
        .ok_or_else(|| {
            annotate(
                io::Error::other("path cannot be represented as UTF-8"),
                path,
            )
        })?
        .as_bytes();
    out.write_all(bytes)?;
    out.write_all(if print0 { b"\0" } else { b"\n" })
}

fn report(name: &str, result: io::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{name}: {e}");
            ExitCode::FAILURE
        }
    }
}

impl Fd {
    pub fn run(self) -> ExitCode {
        let mut out = BufWriter::with_capacity(128 * 1024, io::stdout().lock());
        report("fd", self.write(&mut out).and_then(|()| out.flush()))
    }

    fn write(self, out: &mut impl Write) -> io::Result<()> {
        let folded = self.ignore_case.then(|| self.pattern.to_lowercase());
        for root in self.paths {
            let mut walk = TreeWalk::new(root, self.hidden, self.max_depth.unwrap_or(usize::MAX));
            walk.exclude = self.exclude.clone();
            for entry in walk {
                let TreeNode {
                    path, kind, depth, ..
                } = entry?;
                let selected = match self.selection {
                    Selection::File => kind.is_file(),
                    Selection::Dir => kind.is_dir(),
                    Selection::Both => kind.is_dir() || kind.is_file(),
                };
                // The root directory is just the search scope, not a result.
                if selected
                    && !(depth == 0 && kind.is_dir())
                    && path.file_name().is_some_and(|name| {
                        has_extension(name, &self.extensions)
                            && matches(name, &self.pattern, folded.as_deref())
                    })
                {
                    write_path(out, &path, self.print0)?;
                }
            }
        }
        Ok(())
    }
}

impl Du {
    pub fn run(self) -> ExitCode {
        let mut out = BufWriter::with_capacity(128 * 1024, io::stdout().lock());
        report("du", self.write(&mut out).and_then(|()| out.flush()))
    }

    fn write(self, out: &mut impl Write) -> io::Result<()> {
        #[cfg(not(unix))]
        if self.allocated || self.count_links {
            return Err(io::Error::other(
                "--allocated and --count-links are only supported on Unix",
            ));
        }

        for root in self.paths {
            #[cfg(unix)]
            let mut links = std::collections::HashSet::new();
            let mut sum = 0_u128;
            for entry in TreeWalk::new(root.clone(), true, usize::MAX) {
                let node = entry?;
                if !node.kind.is_file() {
                    continue;
                }
                let metadata = node.metadata()?;
                if !metadata.is_file() {
                    continue;
                }
                #[cfg(unix)]
                let bytes = {
                    use std::os::unix::fs::MetadataExt;
                    if !self.count_links
                        && metadata.nlink() > 1
                        && !links.insert((metadata.dev(), metadata.ino()))
                    {
                        continue;
                    }
                    if self.allocated {
                        u128::from(metadata.blocks()) * 512
                    } else {
                        u128::from(metadata.len())
                    }
                };
                #[cfg(not(unix))]
                let bytes = u128::from(metadata.len());

                sum = sum
                    .checked_add(bytes)
                    .ok_or_else(|| io::Error::other("size exceeds u128"))?;
            }
            write!(out, "{sum}\t")?;
            write_path(out, &root, self.print0)?;
        }
        Ok(())
    }
}
