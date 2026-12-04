use crate::catalog::{extension, installer_hint};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use walkdir::WalkDir;

#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub name: String,
    pub linked: bool,
}

pub fn scan(drive: &Path) -> Vec<Candidate> {
    let mut programs = HashMap::new();
    let mut links = Vec::new();
    let entries = WalkDir::new(drive)
        .min_depth(1)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            !entry.file_type().is_dir()
                || !matches!(
                    name.as_str(),
                    "windows" | "temp" | "cache" | "installer" | "package cache" | "$recycle.bin"
                )
        });
    for entry in entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file())
    {
        let path = entry.into_path();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        match extension(&path).as_str() {
            "exe" if valid_candidate(&path, &name) => {
                let key = path
                    .strip_prefix(drive)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_lowercase();
                programs.insert(
                    key,
                    Candidate {
                        name: display_name(&path),
                        path,
                        linked: false,
                    },
                );
            }
            "lnk" if !noise(&name) => links.push(path),
            _ => (),
        }
    }
    for link in links {
        let Some(target) = shortcut_target(&link) else {
            continue;
        };
        if let Some(candidate) = programs.get_mut(&target) {
            candidate.linked = true;
            candidate.name = display_name(&link);
        }
    }
    let mut found: Vec<_> = programs.into_values().collect();
    found.sort_by(|a, b| {
        b.linked
            .cmp(&a.linked)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });
    found
}

pub fn automatic(candidates: &[Candidate]) -> Option<Candidate> {
    match candidates {
        [only] => Some(only.clone()),
        [first, second, ..] if first.linked && !second.linked => Some(first.clone()),
        _ => None,
    }
}

pub fn paths(candidates: Vec<Candidate>) -> HashSet<PathBuf> {
    candidates
        .into_iter()
        .map(|candidate| candidate.path)
        .collect()
}

fn display_name(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn noise(name: &str) -> bool {
    [
        "unins",
        "uninst",
        "unwise",
        "repair",
        "redistributable",
        "vcredist",
        "vc_redist",
        "dxsetup",
        "crashreport",
        "crashpad",
        "wineboot",
        "winedbg",
        "winebrowser",
        "wmplayer",
        "wordpad",
        "iexplore",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

fn valid_candidate(path: &Path, name: &str) -> bool {
    if noise(name) || installer_hint(path) {
        return false;
    }
    (|| -> std::io::Result<bool> {
        let mut file = File::open(path)?;
        let mut header = [0_u8; 64];
        file.read_exact(&mut header)?;
        if header[0..2] != *b"MZ" {
            return Ok(false);
        }
        let pe = u32::from_le_bytes(header[60..64].try_into().unwrap());
        file.seek(SeekFrom::Start(u64::from(pe)))?;
        let mut signature = [0_u8; 4];
        file.read_exact(&mut signature)?;
        Ok(signature == *b"PE\0\0")
    })()
    .unwrap_or(false)
}

// MS-SHLLINK 2.3. A local LinkInfo target can contain an ANSI or UTF-16 path.
fn shortcut_target(path: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(65536)
        .read_to_end(&mut bytes)
        .ok()?;
    if word(&bytes, 0)? != 0x4c
        || bytes.get(4..20)? != [1, 20, 2, 0, 0, 0, 0, 0, 192, 0, 0, 0, 0, 0, 0, 70]
    {
        return None;
    }
    let flags = word(&bytes, 20)?;
    if flags & 2 == 0 {
        return None;
    }
    let start = if flags & 1 == 0 {
        76
    } else {
        78 + usize::from(short(&bytes, 76)?)
    };
    let size = word(&bytes, start)?;
    let info = bytes.get(start..start.checked_add(size)?)?;
    if word(info, 8)? & 1 == 0 {
        return None;
    }
    let unicode = word(info, 4)? >= 36 && word(info, 28)? != 0;
    let base = link_string(info, word(info, if unicode { 28 } else { 16 })?, unicode)?;
    let suffix =
        link_string(info, word(info, if unicode { 32 } else { 24 })?, unicode).unwrap_or_default();
    let base = base.replace('\\', "/").to_lowercase();
    let suffix = suffix.replace('\\', "/").to_lowercase();
    let base = base.strip_prefix("c:/")?;
    if suffix.is_empty() || base.ends_with(&suffix) || base.ends_with(".exe") {
        Some(base.into())
    } else {
        Some(format!(
            "{}/{}",
            base.trim_end_matches('/'),
            suffix.trim_start_matches('/')
        ))
    }
}

fn word(data: &[u8], size: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(size..size.checked_add(4)?)?.try_into().ok()?) as usize)
}

fn short(data: &[u8], size: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        data.get(size..size.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn link_string(bytes: &[u8], offset: usize, unicode: bool) -> Option<String> {
    if offset == 0 {
        return None;
    }
    let chunk = bytes.get(offset..)?;
    if unicode {
        let utf16: Vec<u16> = chunk
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|value| *value != 0)
            .collect();
        Some(String::from_utf16_lossy(&utf16))
    } else {
        Some(String::from_utf8_lossy(chunk.split(|byte| *byte == 0).next()?).into_owned())
    }
}
