use crate::catalog::{Kind, extension};
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use tempfile::{NamedTempFile, tempdir_in};

const WINE_DIR: &str = "wine-11.0-amd64-wow64";
const WINE_MARKER: &str = ".vialexe-ready-v1";
const FETCH_RANGE: u64 = 8 * 1024 * 1024;

struct Asset {
    label: &'static str,
    file: &'static str,
    base: &'static str,
    sum: &'static str,
    size: u64,
    directory: &'static str,
}

const WINE: [Asset; 4] = [
    Asset {
        label: "Wine",
        file: "wine-11.0-amd64-wow64.tar.xz",
        size: 73144724,
        directory: "",
        base: "https://github.com/Kron4ek/Wine-Builds/releases/download/11.0",
        sum: "39574efa1132c3ca0d5c77dd2eddbe4a49cca0d6cc2c290ff4924493a1c40314",
    },
    Asset {
        label: "Wine Mono",
        file: "wine-mono-10.4.1-x86.msi",
        size: 85504000,
        directory: "mono",
        base: "https://github.com/wine-mono/wine-mono/releases/download/wine-mono-10.4.1",
        sum: "071f4b2887e1c97a11d791ff3d65be9429eed6dec4c2708888bfd546ba358e23",
    },
    Asset {
        label: "Wine Gecko · x86",
        file: "wine-gecko-2.47.4-x86.msi",
        size: 55187968,
        directory: "gecko",
        base: "https://dl.winehq.org/wine/wine-gecko/2.47.4",
        sum: "26cecc47706b091908f7f814bddb074c61beb8063318e9efc5a7f789857793d6",
    },
    Asset {
        label: "Wine Gecko · x64",
        file: "wine-gecko-2.47.4-x86_64.msi",
        size: 53898752,
        directory: "gecko",
        base: "https://dl.winehq.org/wine/wine-gecko/2.47.4",
        sum: "e590b7d988a32d6aa4cf1d8aa3aa3d33766fdd4cf4c89c2dcc2095ecb28d066f",
    },
];

const UMU: Asset = Asset {
    label: "umu-launcher",
    file: "umu-launcher-1.4.4-zipapp.tar",
    size: 430080,
    directory: "",
    base: "https://github.com/Open-Wine-Components/umu-launcher/releases/download/1.4.4",
    sum: "eb590691841f7fad3fc3ad8fd5db4ccb87849fe7948e62b28ece7a4ee48cc851",
};

#[derive(Clone)]
pub struct Runtime {
    pub root: PathBuf,
    pub cache: PathBuf,
}

impl Runtime {
    pub fn ready(&self, kind: Kind) -> bool {
        match kind {
            Kind::App => {
                self.root.join(WINE_DIR).join(WINE_MARKER).is_file() && self.wine().is_file()
            }
            Kind::Game => self.umu().is_file(),
        }
    }

    fn wine(&self) -> PathBuf {
        self.root.join(WINE_DIR).join("bin/wine")
    }
    fn umu(&self) -> PathBuf {
        self.root.join("umu-run-1.4.4")
    }

    pub fn prepare(
        &self,
        kind: Kind,
        cancel: &AtomicBool,
        progress: impl Fn(&str, f64),
    ) -> Result<()> {
        if std::env::consts::ARCH != "x86_64" {
            bail!("x86-64 Linux is required");
        }
        fs::create_dir_all(&self.root)?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.root.join(".lock"))?;
        lock.lock()?;
        check_cancel(cancel)?;
        if self.ready(kind) {
            return Ok(());
        }
        fs::create_dir_all(&self.cache)?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(100)))
            .timeout_connect(Some(Duration::from_secs(12)))
            .timeout_recv_body(Some(Duration::from_secs(72)))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .user_agent("Vialexe/0.1")
            .build()
            .into();

        if kind == Kind::Game {
            let file = self.download(&agent, &UMU, cancel, |fraction| {
                progress(UMU.label, fraction)
            })?;
            let mut archive = tar::Archive::new(File::open(&file)?);
            for entry in archive.entries()? {
                let mut entry = entry?;
                if entry.path()? == Path::new("umu/umu-run")
                    && entry.header().entry_type().is_file()
                {
                    let mut stage = NamedTempFile::new_in(&self.root)?;
                    io::copy(&mut entry, &mut stage)?;
                    check_cancel(cancel)?;
                    stage
                        .as_file()
                        .set_permissions(fs::Permissions::from_mode(0o700))?;
                    stage.persist(self.umu())?;
                    let _ = fs::remove_file(file);
                    return Ok(());
                }
            }
            bail!("Missing umu-run in archive");
        }

        let bytes: u64 = WINE.iter().map(|asset| asset.size).sum();
        let mut complete = 0;
        let mut files = Vec::with_capacity(WINE.len());
        for asset in &WINE {
            progress(asset.label, 0.9 * complete as f64 / bytes as f64);
            let path = self.download(&agent, asset, cancel, |fraction| {
                progress(
                    asset.label,
                    0.9 * (complete as f64 + fraction * asset.size as f64) / bytes as f64,
                );
            })?;
            complete += asset.size;
            files.push(path);
        }
        progress("", 0.93);
        self.unpack_wine(&files, cancel)?;
        for file in files {
            let _ = fs::remove_file(file);
        }
        Ok(())
    }

    fn download(
        &self,
        agent: &ureq::Agent,
        asset: &Asset,
        cancel: &AtomicBool,
        report: impl Fn(f64),
    ) -> Result<PathBuf> {
        check_cancel(cancel)?;
        let target = self.cache.join(asset.file);
        if target.is_file() {
            if verified(&target, asset)? {
                return Ok(target);
            }
            fs::remove_file(&target)?;
        }
        let partial = self.cache.join(format!("{}.part", asset.file));
        if file_size(&partial) > asset.size {
            fs::remove_file(&partial)?;
        }
        let mut failures = 0;
        while file_size(&partial) < asset.size {
            check_cancel(cancel)?;
            match transfer(agent, asset, &partial, cancel, &report) {
                Ok(()) => failures = 0,
                Err(error) => {
                    check_cancel(cancel)?;
                    failures += 1;
                    if failures == 3 {
                        return Err(error).with_context(|| format!("{}", asset.label));
                    }
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }
        check_cancel(cancel)?;
        if !verified(&partial, asset)? {
            fs::remove_file(&partial)?;
            bail!("SHA-256 mismatch: {}", asset.label);
        }
        fs::rename(partial, &target)?;
        Ok(target)
    }

    fn unpack_wine(&self, files: &[PathBuf], cancel: &AtomicBool) -> Result<()> {
        let stage = tempdir_in(&self.root)?;
        let decoder = xz2::read::XzDecoder::new(File::open(&files[0])?);
        for entry in tar::Archive::new(decoder).entries()? {
            check_cancel(cancel)?;
            entry?.unpack_in(stage.path())?;
        }
        let extracted = stage.path().join(WINE_DIR);
        if !extracted.join("bin/wine").is_file() {
            bail!("Missing Wine executable");
        }
        for (asset, file) in WINE[1..].iter().zip(&files[1..]) {
            let dir = extracted.join("share/wine").join(asset.directory);
            fs::create_dir_all(&dir)?;
            fs::copy(file, dir.join(asset.file))?;
        }
        check_cancel(cancel)?;
        fs::write(extracted.join(WINE_MARKER), b"Wine 11.0\n")?;
        let target = self.root.join(WINE_DIR);
        let old = stage.path().join("previous");
        if target.symlink_metadata().is_ok() {
            fs::rename(&target, &old)?;
        }
        if let Err(error) = fs::rename(extracted, &target) {
            if old.symlink_metadata().is_ok() {
                fs::rename(old, target)?;
            }
            return Err(error.into());
        }
        Ok(())
    }

    pub fn launch(&self, kind: Kind, path: &Path, prefix: &Path, log: &Path) -> Result<Child> {
        if !path.is_file() || !matches!(extension(path).as_str(), "exe" | "msi") {
            bail!("Invalid launch file");
        }
        let parent = path.parent().context("Missing file directory")?;
        fs::create_dir_all(prefix.parent().context("Missing prefix directory")?)?;
        fs::create_dir_all(log.parent().context("Missing log directory")?)?;
        let output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(log)?;
        let mut command = self.runner(kind, prefix, parent)?;
        if extension(path) == "msi" {
            command.args(["msiexec.exe", "/i"]);
        }
        command.arg(path).stderr(output.try_clone()?).stdout(output);
        Ok(command.spawn()?)
    }

    pub fn configure_window(&self, kind: Kind, prefix: &Path) -> Result<std::process::ExitStatus> {
        fs::create_dir_all(prefix)?;
        let status = self.runner(kind, prefix, prefix)?.arg("winecfg").status()?;
        Ok(status)
    }

    fn runner(&self, kind: Kind, prefix: &Path, directory: &Path) -> Result<Command> {
        let mut command = match kind {
            Kind::App => Command::new(self.wine()),
            Kind::Game => {
                let proton = self.root.join("proton");
                fs::create_dir_all(&proton)?;
                let mut umu = Command::new("python3");
                umu.arg(self.umu())
                    .envs([
                        ("GAMEID", "0"),
                        ("PROTONPATH", "GE-Proton"),
                        ("PROTON_VERB", "waitforexitandrun"),
                    ])
                    .env("UMU_FOLDERS_PATH", proton)
                    .env("STEAM_COMPAT_LIBRARY_PATHS", directory);
                umu
            }
        };
        for variable in [
            "WINEARCH",
            "WINELOADER",
            "WINESERVER",
            "WINEDLLPATH",
            "WINEBUILDDIR",
            "WINEDATADIR",
            "UMU_NO_RUNTIME",
            "UMU_NO_PROTON",
        ] {
            command.env_remove(variable);
        }
        command
            .current_dir(directory)
            .env("WINEPREFIX", prefix)
            .stdin(Stdio::null());
        Ok(command)
    }

    pub fn settle_wine(&self, prefix: &Path) {
        let Ok(mut waiter) = Command::new(self.root.join(WINE_DIR).join("bin/wineserver"))
            .arg("-w")
            .env("WINEPREFIX", prefix)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        for _ in 0..60 {
            if !matches!(waiter.try_wait(), Ok(None)) {
                return;
            }
            thread::sleep(Duration::from_millis(200));
        }
        let _ = waiter.kill();
        let _ = waiter.wait();
    }
}

fn file_size(path: &Path) -> u64 {
    path.metadata().map(|entry| entry.len()).unwrap_or(0)
}

fn check_cancel(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!("Cancelled");
    }
    Ok(())
}

fn verified(path: &Path, asset: &Asset) -> Result<bool> {
    if file_size(path) != asset.size {
        return Ok(false);
    }
    let mut digest = Sha256::new();
    io::copy(&mut File::open(path)?, &mut digest)?;
    Ok(format!("{:x}", digest.finalize()) == asset.sum)
}

fn transfer(
    agent: &ureq::Agent,
    asset: &Asset,
    file: &Path,
    cancel: &AtomicBool,
    report: &impl Fn(f64),
) -> Result<()> {
    let mut offset = file_size(file);
    let mut end = (offset + FETCH_RANGE).min(asset.size) - 1;
    let mut response = agent
        .get(format!("{}/{}", asset.base, asset.file))
        .header("Range", format!("bytes={offset}-{end}"))
        .header("Accept-Encoding", "identity")
        .call()?;
    match response.status().as_u16() {
        206 => {
            let expected = format!("bytes {offset}-{end}/{}", asset.size);
            if response
                .headers()
                .get("Content-Range")
                .and_then(|v| v.to_str().ok())
                != Some(expected.as_str())
            {
                bail!("Unexpected Content-Range");
            }
        }
        200 => {
            offset = 0;
            end = asset.size - 1;
        }
        status => bail!("HTTP {status}"),
    }
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .mode(0o600)
        .truncate(offset == 0)
        .append(offset != 0)
        .open(file)?;
    let mut reader = response.body_mut().as_reader();
    let mut data = [0_u8; 65536];
    let mut last_percent = None;
    while offset <= end {
        check_cancel(cancel)?;
        let limit = (end + 1 - offset).min(data.len() as u64) as usize;
        let read = reader.read(&mut data[..limit])?;
        if read == 0 {
            bail!("Incomplete download");
        }
        file.write_all(&data[..read])?;
        offset += read as u64;
        let percent = offset * 100 / asset.size;
        if last_percent != Some(percent) {
            report(percent as f64 / 100.0);
            last_percent = Some(percent);
        }
    }
    Ok(())
}
