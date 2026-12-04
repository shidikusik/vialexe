use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Ru,
    En,
}

impl Language {
    pub fn text<'a>(self, ru: &'a str, en: &'a str) -> &'a str {
        match self {
            Self::Ru => ru,
            Self::En => en,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    App,
    Game,
}

impl Kind {
    pub fn engine(self) -> &'static str {
        match self {
            Self::App => "Wine",
            Self::Game => "Proton",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Entry {
    pub id: Uuid,
    pub kind: Kind,
    pub name: String,
    pub source: PathBuf,
    pub executable: Option<PathBuf>,
}

impl Entry {
    pub fn new(kind: Kind, source: PathBuf, installer: bool) -> Self {
        Self {
            id: Uuid::new_v4(),
            kind,
            name: source
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            executable: (!installer).then(|| source.clone()),
            source,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Launch {
    pub id: Uuid,
    pub entry: Uuid,
    pub file: PathBuf,
    pub exit_code: Option<i32>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct State {
    pub language: Language,
    pub setup_complete: bool,
    pub entries: Vec<Entry>,
    pub history: Vec<Launch>,
}

pub struct Catalog {
    pub root: PathBuf,
    pub state: State,
    pub read_error: Option<String>,
}

impl Catalog {
    pub fn open(root: PathBuf) -> Self {
        let available = match fs::read(root.join("catalog.json")) {
            Ok(raw) => serde_json::from_slice(&raw).context("catalog.json"),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
            Err(error) => Err(error.into()),
        };
        match available {
            Ok(state) => Self {
                root,
                state,
                read_error: None,
            },
            Err(error) => Self {
                root,
                state: State::default(),
                read_error: Some(error.to_string()),
            },
        }
    }

    pub fn update(&mut self, change: impl FnOnce(&mut State)) -> Result<()> {
        if let Some(error) = &self.read_error {
            anyhow::bail!("catalog.json: {error}");
        }
        let mut state = self.state.clone();
        change(&mut state);
        fs::create_dir_all(&self.root)?;
        let mut staged = NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer_pretty(&mut staged, &state)?;
        staged.as_file().sync_all()?;
        staged.persist(self.root.join("catalog.json"))?;
        self.state = state;
        Ok(())
    }

    pub fn prefix(&self, entry: &Entry) -> PathBuf {
        self.root.join("prefixes").join(entry.id.to_string())
    }

    pub fn drive(&self, entry: &Entry) -> PathBuf {
        let prefix = self.prefix(entry);
        match entry.kind {
            Kind::App => prefix,
            Kind::Game => prefix.join("pfx"),
        }
        .join("drive_c")
    }

    pub fn journal(&self, launch: Uuid) -> PathBuf {
        self.root.join("logs").join(format!("{launch}.log"))
    }
}

pub fn xdg_path(variable: &str, relative: &str) -> PathBuf {
    env::var_os(variable)
        .map(PathBuf::from)
        .filter(|value| value.is_absolute())
        .unwrap_or_else(|| {
            env::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(relative)
        })
}

pub fn extension(file: &Path) -> String {
    file.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

pub fn installer_hint(file: &Path) -> bool {
    if extension(file) == "msi" {
        return true;
    }
    let stem = file
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    stem.starts_with("setup")
        || stem.starts_with("install")
        || stem.starts_with("установ")
        || stem
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| matches!(word, "installer" | "setup"))
}
