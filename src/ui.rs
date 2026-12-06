use crate::{appearance, graphics};
use gtk::{gdk, gio, glib, prelude::*};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use uuid::Uuid;
use vialexe::{
    catalog::{
        Appearance, Catalog, Entry, Kind, Language, Launch, extension, installer_hint, xdg_path,
    },
    discovery::{self, Candidate},
    pe::Image,
    runtime::Runtime,
};

struct Setup {
    page: gtk::Box,
    title: gtk::Label,
    subtitle: gtk::Label,
    language: gtk::DropDown,
    note: gtk::Label,
    description: gtk::Label,
    progress: gtk::ProgressBar,
    start: gtk::Button,
    cancel: gtk::Button,
    artwork: graphics::Artwork,
}

struct Workspace {
    _root: gtk::Box,
    pages: gtk::Stack,
    navigation: [(gtk::Button, &'static str); 3],
    notice: gtk::Box,
    status: gtk::Label,
    detail: gtk::Label,
    notice_actions: gtk::Box,
    library: gtk::Box,
    library_search: gtk::SearchEntry,
    library_kind: gtk::DropDown,
    library_favorites: gtk::ToggleButton,
    history: gtk::Box,
    recent: gtk::Box,
    add_app: gtk::Button,
    add_game: gtk::Button,
    artwork: graphics::Artwork,
}

#[derive(Clone)]
struct Request {
    entry: Entry,
    file: PathBuf,
    find_program: bool,
}

enum PrepEvent {
    Progress(String, f64),
    Done(Result<(), String>),
}
enum RunEvent {
    Started,
    Done(i32, Vec<Candidate>),
    Failed(String),
}

pub struct Ui {
    window: gtk::ApplicationWindow,
    screen: gtk::Stack,
    setup: Setup,
    main: RefCell<Option<Workspace>>,
    catalog: RefCell<Catalog>,
    language: Cell<Language>,
    runtime: Runtime,
    preparing: RefCell<Option<Arc<AtomicBool>>>,
    pending: RefCell<Option<Request>>,
    launched: RefCell<HashSet<Uuid>>,
    last: Cell<Option<Uuid>>,
    choosing: Cell<bool>,
    closed: Cell<bool>,
    motion: Cell<bool>,
    appearance_css: gtk::CssProvider,
}

impl Ui {
    pub fn new(app: &gtk::Application) -> Rc<Self> {
        let root = xdg_path("XDG_DATA_HOME", ".local/share").join("vialexe");
        let catalog = Catalog::open(root.clone());
        let screen = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(220)
            .build();
        let window = gtk::ApplicationWindow::builder()
            .application(app)
            .title("Vialexe")
            .default_width(1050)
            .default_height(680)
            .child(&screen)
            .build();
        window.add_css_class("vialexe");
        window.set_titlebar(Some(&header()));
        let setup = Setup::new();
        let appearance_css = gtk::CssProvider::new();
        gtk::style_context_add_provider_for_display(
            &gtk::prelude::WidgetExt::display(&window),
            &appearance_css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
        screen.add_named(&setup.page, Some("setup"));
        let ui = Rc::new(Self {
            window,
            screen,
            setup,
            main: RefCell::new(None),
            language: Cell::new(catalog.state.language),
            catalog: RefCell::new(catalog),
            runtime: Runtime {
                root: root.join("runtime"),
                cache: xdg_path("XDG_CACHE_HOME", ".cache").join("vialexe/downloads"),
            },
            preparing: RefCell::new(None),
            pending: RefCell::new(None),
            launched: RefCell::new(HashSet::new()),
            last: Cell::new(None),
            choosing: Cell::new(false),
            closed: Cell::new(false),
            motion: Cell::new(false),
            appearance_css,
        });
        ui.setup
            .language
            .set_selected(u32::from(ui.language.get() == Language::En));
        ui.refresh_setup();
        ui.apply_appearance();
        if let Some(settings) = gtk::Settings::default() {
            let weak = Rc::downgrade(&ui);
            settings.connect_gtk_enable_animations_notify(move |_| {
                if let Some(ui) = weak.upgrade() {
                    ui.apply_appearance();
                }
            });
        }
        ui.bind(&ui.setup.start, |ui| ui.prepare(Kind::App));
        ui.bind(&ui.setup.cancel, |ui| {
            if let Some(cancel) = ui.preparing.borrow().as_ref() {
                cancel.store(true, Ordering::Relaxed);
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.setup.language.connect_selected_notify(move |selector| {
            if let Some(ui) = weak.upgrade() {
                ui.language.set(if selector.selected() == 1 {
                    Language::En
                } else {
                    Language::Ru
                });
                ui.refresh_setup();
            }
        });
        let weak = Rc::downgrade(&ui);
        ui.window.connect_close_request(move |window| {
            if let Some(ui) = weak.upgrade() {
                if !ui.launched.borrow().is_empty() {
                    window.set_visible(false);
                    return glib::Propagation::Stop;
                }
                ui.closed.set(true);
                if let Some(cancel) = ui.preparing.borrow().as_ref() {
                    cancel.store(true, Ordering::Relaxed);
                }
            }
            glib::Propagation::Proceed
        });
        let open = gio::SimpleAction::new("open", None);
        let weak = Rc::downgrade(&ui);
        open.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.choose(Kind::App, None);
            }
        });
        ui.window.add_action(&open);
        app.set_accels_for_action("win.open", &["<Control>o"]);
        let search = gio::SimpleAction::new("search", None);
        let weak = Rc::downgrade(&ui);
        search.connect_activate(move |_, _| {
            if let Some(ui) = weak.upgrade() {
                ui.switch("library");
                if let Some(main) = ui.main.borrow().as_ref() {
                    main.library_search.grab_focus();
                }
            }
        });
        ui.window.add_action(&search);
        app.set_accels_for_action("win.search", &["<Control>f"]);
        if ui.catalog.borrow().state.setup_complete && ui.runtime.ready(Kind::App) {
            ui.show_workspace();
        }
        ui
    }

    pub fn present(&self) {
        self.window.present();
    }
    pub fn closed(&self) -> bool {
        self.closed.get()
    }
    fn t<'a>(&self, ru: &'a str, en: &'a str) -> &'a str {
        self.language.get().text(ru, en)
    }

    fn bind(self: &Rc<Self>, btn: &gtk::Button, activate: impl Fn(&Rc<Self>) + 'static) {
        let weak = Rc::downgrade(self);
        btn.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                activate(&ui);
            }
        });
    }

    fn refresh_setup(&self) {
        self.setup
            .title
            .set_text(self.t("Настроим Vialexe", "Set up Vialexe"));
        self.setup
            .subtitle
            .set_text(self.t("Выберите язык интерфейса", "Choose your interface language"));
        self.setup.note.set_text(self.t(
            "Vialexe скачает Wine и базовые компоненты · 255 МБ",
            "Vialexe downloads Wine and its basics · 255 MB",
        ));
        self.setup
            .start
            .set_label(self.t("Начать настройку", "Start setup"));
        self.setup.cancel.set_label(self.t("Отменить", "Cancel"));
    }

    pub fn invalid_selection(&self) {
        self.notice(
            self.t(
                "Выберите один файл .exe или .msi",
                "Choose one .exe or .msi file",
            ),
            "",
        );
    }

    fn show_workspace(self: &Rc<Self>) {
        if self.main.borrow().is_some() {
            return;
        }
        let workspace = Workspace::new(self);
        self.screen.add_named(&workspace._root, Some("workspace"));
        self.main.replace(Some(workspace));
        self.apply_appearance();
        self.screen.set_visible_child_name("workspace");
        self.switch("launch");
        self.refresh_lists();
    }

    fn switch(&self, name: &str) {
        if let Some(main) = self.main.borrow().as_ref() {
            main.pages.set_visible_child_name(name);
            for (button, page) in &main.navigation {
                if *page == name {
                    button.add_css_class("selected");
                } else {
                    button.remove_css_class("selected");
                }
            }
        }
    }

    fn choose(self: &Rc<Self>, kind: Kind, existing: Option<Entry>) {
        if self.choosing.get() || self.main.borrow().is_none() || self.preparing.borrow().is_some()
        {
            return;
        }
        self.choosing.set(true);
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(if existing.is_some() {
            "*.exe"
        } else {
            "*.exe, *.msi"
        }));
        filter.add_suffix("exe");
        if existing.is_none() {
            filter.add_suffix("msi");
        }
        let store = gio::ListStore::new::<gtk::FileFilter>();
        store.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .modal(true)
            .filters(&store)
            .default_filter(&filter)
            .title(self.t("Выберите файл Windows", "Choose a Windows file"))
            .accept_label(if existing.is_some() {
                self.t("Сохранить", "Save")
            } else {
                self.t("Открыть", "Open")
            })
            .build();
        if let Some(entry) = &existing {
            let drive = self.catalog.borrow().drive(entry);
            if drive.is_dir() {
                dialog.set_initial_folder(Some(&gio::File::for_path(drive)));
            }
        }
        let weak = Rc::downgrade(self);
        dialog.open(Some(&self.window), gio::Cancellable::NONE, move |result| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            ui.choosing.set(false);
            match result {
                Ok(file) => match existing {
                    Some(entry) => {
                        let Some(path) = file
                            .path()
                            .filter(|path| extension(path) == "exe" && path.is_file())
                        else {
                            ui.invalid_selection();
                            return;
                        };
                        let name = path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        ui.save_candidate(entry.id, path, name);
                    }
                    None => ui.open_file(file.path(), kind),
                },
                Err(error)
                    if !error.matches(gtk::DialogError::Dismissed)
                        && !error.matches(gtk::DialogError::Cancelled) =>
                {
                    ui.notice(
                        ui.t("Не удалось открыть файл", "Could not open the file"),
                        &error.to_string(),
                    )
                }
                Err(_) => (),
            }
        });
    }

    pub fn open_file(self: &Rc<Self>, file: Option<PathBuf>, kind: Kind) {
        let Some(file) =
            file.filter(|file| matches!(extension(file).as_str(), "exe" | "msi") && file.is_file())
        else {
            self.invalid_selection();
            return;
        };
        let existing = self
            .catalog
            .borrow()
            .state
            .entries
            .iter()
            .find(|entry| entry.source == file && entry.kind == kind)
            .cloned();
        let entry =
            existing.unwrap_or_else(|| Entry::new(kind, file.clone(), installer_hint(&file)));
        self.request(Request {
            entry,
            file,
            find_program: true,
        });
    }

    fn request(self: &Rc<Self>, request: Request) {
        if self.launched.borrow().contains(&request.entry.id) {
            self.notice(
                self.t("Уже запущено", "Already running"),
                request.entry.display_name(),
            );
            return;
        }
        if self.preparing.borrow().is_some() {
            if self.main.borrow().is_none() {
                self.pending.replace(Some(request));
            }
            return;
        }
        if self.main.borrow().is_none() {
            *self.pending.borrow_mut() = Some(request);
            self.setup.description.set_visible(true);
            self.setup.description.set_text(self.t(
                "Файл откроется после настройки.",
                "Your file will open after setup.",
            ));
        } else if self.runtime.ready(request.entry.kind) {
            self.run(request);
        } else {
            let kind = request.entry.kind;
            self.pending.replace(Some(request));
            self.prepare(kind);
        }
    }

    fn prepare(self: &Rc<Self>, kind: Kind) {
        if self.preparing.borrow().is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.preparing.replace(Some(cancel.clone()));
        let onboarding = self.main.borrow().is_none();
        if onboarding {
            self.setup.language.set_sensitive(false);
            self.setup.start.set_visible(false);
            self.setup.cancel.set_visible(true);
            self.setup.progress.set_fraction(0.0);
            self.setup.progress.set_visible(true);
            self.setup.description.set_visible(true);
            self.setup
                .description
                .set_text(self.t("Проверяем компоненты…", "Checking components…"));
        } else {
            self.notice(
                self.t("Подготавливаем среду", "Preparing runtime"),
                kind.engine(),
            );
            self.notice_button(self.t("Отменить", "Cancel"), |ui| {
                if let Some(cancel) = ui.preparing.borrow().as_ref() {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
            self.toggle_add(false);
        }
        let (send, events) = mpsc::channel();
        let runtime = self.runtime.clone();
        let cancelled = cancel.clone();
        thread::spawn(move || {
            let result = runtime
                .prepare(kind, &cancelled, |asset, fraction| {
                    let _ = send.send(PrepEvent::Progress(asset.into(), fraction));
                })
                .map_err(|error| format!("{error:#}"));
            let _ = send.send(PrepEvent::Done(result));
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(ui) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if ui.closed.get() {
                return glib::ControlFlow::Break;
            }
            for event in events.try_iter() {
                match event {
                    PrepEvent::Progress(asset, fraction) if !cancel.load(Ordering::Relaxed) => {
                        let copy = if asset.is_empty() {
                            ui.t("Распаковываем Wine…", "Unpacking Wine…").into()
                        } else {
                            format!(
                                "{} {asset} · {:.0}%",
                                ui.t("Загрузка", "Downloading"),
                                fraction * 100.
                            )
                        };
                        if onboarding {
                            ui.setup.description.set_text(&copy);
                            ui.setup.progress.set_fraction(fraction);
                        } else if let Some(main) = ui.main.borrow().as_ref() {
                            main.detail.set_text(&copy);
                        }
                    }
                    PrepEvent::Progress(..) => (),
                    PrepEvent::Done(result) => {
                        ui.preparing.replace(None);
                        ui.prepared(kind, onboarding, cancel.load(Ordering::Relaxed), result);
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    fn prepared(
        self: &Rc<Self>,
        kind: Kind,
        onboarding: bool,
        cancelled: bool,
        result: Result<(), String>,
    ) {
        if onboarding {
            self.setup.cancel.set_visible(false);
            self.setup.language.set_sensitive(true);
            self.setup.start.set_visible(true);
        } else {
            self.toggle_add(true);
        }
        if cancelled || result.is_err() {
            let title = if cancelled {
                self.t("Загрузка приостановлена", "Download paused")
            } else {
                self.t("Не удалось завершить загрузку", "Download could not finish")
            };
            let detail = if cancelled {
                self.t(
                    "При повторе загрузка продолжится.",
                    "Resume to continue the download.",
                )
                .into()
            } else {
                result.err().unwrap_or_default()
            };
            if onboarding {
                self.setup
                    .description
                    .set_text(&format!("{title}\n{detail}"));
                self.setup.start.set_label(self.t("Продолжить", "Resume"));
            } else {
                self.notice(title, &detail);
                self.notice_button(self.t("Повторить", "Retry"), move |ui| {
                    ui.prepare(kind)
                });
            }
            return;
        }
        if onboarding {
            if let Err(error) = self.catalog.borrow_mut().update(|state| {
                state.language = self.language.get();
                state.setup_complete = true;
            }) {
                self.setup.description.set_text(&error.to_string());
                return;
            }
            self.setup.progress.set_fraction(1.0);
            self.setup
                .description
                .set_text(self.t("Готово к запуску", "Ready to launch"));
            let weak = Rc::downgrade(self);
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                if let Some(ui) = weak.upgrade() {
                    if ui.closed.get() {
                        return;
                    }
                    ui.show_workspace();
                    let request = ui.pending.replace(None);
                    if let Some(request) = request {
                        ui.request(request);
                    }
                }
            });
        } else {
            let request = self.pending.replace(None);
            if let Some(request) = request {
                self.run(request);
            }
        }
    }

    fn toggle_add(&self, enabled: bool) {
        if let Some(main) = self.main.borrow().as_ref() {
            main.add_app.set_sensitive(enabled);
            main.add_game.set_sensitive(enabled);
        }
    }

    fn notice(&self, title: &str, detail: &str) {
        if let Some(main) = self.main.borrow().as_ref() {
            clear(&main.notice_actions);
            main.status.set_text(title);
            main.detail.set_text(detail);
            main.detail.set_visible(!detail.is_empty());
            main.notice.set_visible(true);
        } else {
            self.setup.description.set_visible(true);
            self.setup.description.set_text(title);
        }
    }

    fn notice_button(self: &Rc<Self>, title: &str, action: impl Fn(&Rc<Self>) + 'static) {
        if let Some(main) = self.main.borrow().as_ref() {
            let button = press(title, "secondary", None);
            self.bind(&button, action);
            main.notice_actions.append(&button);
        }
    }

    fn run(self: &Rc<Self>, request: Request) {
        let Request {
            entry,
            file,
            find_program,
        } = request;
        if !file.is_file() {
            self.notice(
                self.t("Файл больше недоступен", "This file is no longer available"),
                &file.to_string_lossy(),
            );
            return;
        }
        let (prefix, drive, log, event) = {
            let mut catalog = self.catalog.borrow_mut();
            if let Err(error) = catalog.update(|state| {
                if !state.entries.iter().any(|item| item.id == entry.id) {
                    state.entries.push(entry.clone());
                }
            }) {
                self.notice(
                    self.t("Библиотека недоступна", "Could not save the library"),
                    &error.to_string(),
                );
                return;
            }
            let event = Launch {
                id: Uuid::new_v4(),
                entry: entry.id,
                file: file.clone(),
                exit_code: None,
            };
            (
                catalog.prefix(&entry),
                catalog.drive(&entry),
                catalog.journal(event.id),
                event,
            )
        };
        self.launched.borrow_mut().insert(entry.id);
        self.last.set(Some(event.id));
        let engine_note = if entry.kind == Kind::Game {
            self.t(
                "Proton сам скачает игровую среду, если она ещё не готова.",
                "Proton downloads the gaming runtime if needed.",
            )
        } else {
            self.t("Открываем через Wine", "Opening with Wine")
        };
        self.notice(entry.display_name(), engine_note);
        self.notice_button(self.t("Журнал", "Log"), move |ui| {
            ui.show_log(event.id)
        });
        self.refresh_lists();

        let runtime = self.runtime.clone();
        let (sender, events) = mpsc::channel();
        let kind = entry.kind;
        let log_file = log.clone();
        thread::spawn(move || {
            let before = if find_program {
                discovery::paths(discovery::scan(&drive))
            } else {
                HashSet::new()
            };
            let mut process = match runtime.launch(kind, &file, &prefix, &log_file) {
                Ok(process) => process,
                Err(error) => {
                    let _ = sender.send(RunEvent::Failed(format!("{error:#}")));
                    return;
                }
            };
            let _ = sender.send(RunEvent::Started);
            let code = process
                .wait()
                .ok()
                .and_then(|exit| exit.code())
                .unwrap_or(-1);
            if find_program && installer_hint(&file) && kind == Kind::App {
                runtime.settle_wine(&prefix);
            }
            let installed = if find_program && (code == 0 || code == 194 || code == 105) {
                discovery::scan(&drive)
                    .into_iter()
                    .filter(|candidate| !before.contains(&candidate.path))
                    .collect()
            } else {
                Vec::new()
            };
            let _ = sender.send(RunEvent::Done(code, installed));
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(400), move || {
            let Some(ui) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if kind == Kind::Game && ui.last.get() == Some(event.id) {
                if let Some(line) = read_log(&log)
                    .lines()
                    .rev()
                    .find(|line| line.starts_with("INFO: "))
                {
                    if let Some(main) = ui.main.borrow().as_ref() {
                        main.detail.set_text(line.trim_start_matches("INFO: "));
                    }
                }
            }
            for message in events.try_iter() {
                match message {
                    RunEvent::Started => {
                        if let Err(error) = ui.catalog.borrow_mut().update(|state| {
                            state.history.insert(0, event.clone());
                            state.history.truncate(40);
                        }) {
                            ui.notice(
                                ui.t("Не удалось сохранить историю", "Could not save history"),
                                &error.to_string(),
                            );
                        }
                        ui.refresh_lists();
                    }
                    RunEvent::Done(code, installed) => {
                        ui.launched.borrow_mut().remove(&entry.id);
                        if let Err(error) = ui.catalog.borrow_mut().update(|state| {
                            if let Some(item) =
                                state.history.iter_mut().find(|item| item.id == event.id)
                            {
                                item.exit_code = Some(code);
                            }
                        }) {
                            ui.notice(
                                ui.t(
                                    "Не удалось сохранить результат",
                                    "Could not save the result",
                                ),
                                &error.to_string(),
                            );
                        }
                        ui.launch_finished(&entry, event.id, code, installed);
                        return glib::ControlFlow::Break;
                    }
                    RunEvent::Failed(error) => {
                        ui.launched.borrow_mut().remove(&entry.id);
                        ui.notice(
                            ui.t("Не удалось открыть файл", "Could not open the file"),
                            &error,
                        );
                        ui.refresh_lists();
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    }

    fn launch_finished(
        self: &Rc<Self>,
        entry: &Entry,
        id: Uuid,
        code: i32,
        installed: Vec<Candidate>,
    ) {
        let current = self.last.get() == Some(id);
        if let Some(candidate) = discovery::automatic(&installed) {
            self.save_candidate(entry.id, candidate.path, candidate.name);
        } else if !installed.is_empty() {
            self.candidates(entry.clone(), installed);
        } else if current && !matches!(code, 0 | 105 | 194) {
            let detail = format!("{} · {} {code}", entry.name, self.t("код", "exit code"));
            self.notice(
                self.t("Запуск завершился с ошибкой", "Launch ended with an error"),
                &detail,
            );
            self.notice_button(self.t("Журнал", "Log"), move |ui| ui.show_log(id));
        } else if current {
            let waiting = self
                .catalog
                .borrow()
                .state
                .entries
                .iter()
                .any(|item| item.id == entry.id && item.executable.is_none());
            if waiting {
                self.switch("library");
                self.notice(
                    self.t(
                        "Проверьте установленную программу",
                        "Check the installed program",
                    ),
                    self.t(
                        "Выберите файл запуска в библиотеке.",
                        "Choose the executable from your library.",
                    ),
                );
            } else {
                self.notice(
                    self.t("Запуск завершён", "Launch finished"),
                    entry.display_name(),
                );
            }
        }
        self.refresh_lists();
        if !self.window.is_visible() && self.launched.borrow().is_empty() {
            self.window.close();
        }
    }

    fn candidates(self: &Rc<Self>, entry: Entry, files: Vec<Candidate>) {
        let (dialog, body) = self.dialog(
            self.t("Выберите программу", "Choose the installed program"),
            570,
            350,
        );
        body.append(&caption(
            self.t(
                "Установщик добавил несколько файлов запуска.",
                "The installer added several executables.",
            ),
            "muted",
            true,
        ));
        let scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .build();
        let list = column(0);
        list.add_css_class("collection");
        for candidate in files {
            let row = item_row(
                "application-x-executable-symbolic",
                &candidate.name,
                &format!(
                    "{} · {}",
                    self.image_detail(candidate.image),
                    candidate.path.display()
                ),
            );
            row.set_tooltip_text(Some(&candidate.path.to_string_lossy()));
            let select = press(self.t("Выбрать", "Choose"), "secondary", None);
            let target = dialog.downgrade();
            self.bind(&select, move |ui| {
                ui.save_candidate(entry.id, candidate.path.clone(), candidate.name.clone());
                if let Some(dialog) = target.upgrade() {
                    dialog.close();
                }
            });
            row.append(&select);
            list.append(&row);
        }
        let browse = press(
            self.t("Выбрать другой файл", "Choose another file"),
            "secondary",
            None,
        );
        let target = dialog.downgrade();
        self.bind(&browse, move |ui| {
            if let Some(dialog) = target.upgrade() {
                dialog.close();
            }
            ui.choose(entry.kind, Some(entry.clone()));
        });
        scroll.set_child(Some(&list));
        body.append(&scroll);
        body.append(&browse);
        dialog.present();
    }

    fn save_candidate(self: &Rc<Self>, id: Uuid, path: PathBuf, name: String) {
        let result = self.catalog.borrow_mut().update(|state| {
            if let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) {
                entry.executable = Some(path);
                entry.name = name.clone();
            }
        });
        if let Err(error) = result {
            self.notice(
                self.t(
                    "Не удалось сохранить программу",
                    "Could not save the program",
                ),
                &error.to_string(),
            );
            return;
        }
        self.switch("library");
        self.notice(
            self.t(
                "Программа добавлена в библиотеку",
                "Program saved to your library",
            ),
            &name,
        );
        self.refresh_lists();
    }

    fn update_entry(self: &Rc<Self>, id: Uuid, change: impl FnOnce(&mut Entry)) {
        let result = self.catalog.borrow_mut().update(|state| {
            if let Some(entry) = state.entries.iter_mut().find(|entry| entry.id == id) {
                change(entry);
            }
        });
        match result {
            Ok(()) => self.refresh_library(),
            Err(error) => self.notice(
                self.t("Не удалось сохранить изменения", "Could not save changes"),
                &error.to_string(),
            ),
        }
    }

    fn entry_settings(self: &Rc<Self>, id: Uuid) {
        let Some(entry) = self
            .catalog
            .borrow()
            .state
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .cloned()
        else {
            return;
        };
        let (dialog, body) = self.dialog(self.t("Настройки записи", "Entry settings"), 510, 235);
        let name = gtk::Entry::builder()
            .text(entry.display_name())
            .placeholder_text(self.t("Название", "Name"))
            .activates_default(true)
            .build();
        let save = press(self.t("Сохранить", "Save"), "primary", None);
        dialog.set_default_widget(Some(&save));
        let weak_dialog = dialog.downgrade();
        let input = name.clone();
        self.bind(&save, move |ui| {
            let new_name = input.text();
            let trimmed = new_name.trim();
            if trimmed.is_empty() {
                input.grab_focus();
                return;
            }
            ui.update_entry(id, |entry| {
                entry.custom_name = (trimmed != entry.name).then(|| trimmed.to_owned());
            });
            if let Some(dialog) = weak_dialog.upgrade() {
                dialog.close();
            }
        });
        body.append(&caption(self.t("Название", "Name"), "row-title", false));
        body.append(&name);
        body.append(&save);
        let file = entry.executable.as_ref().unwrap_or(&entry.source);
        let file_info = if extension(file) == "msi" {
            self.t("Установщик MSI", "MSI installer").to_owned()
        } else {
            Image::read(file)
                .map(|image| self.image_detail(image))
                .unwrap_or_else(|_| {
                    self.t("Заголовок EXE недоступен", "EXE header unavailable")
                        .to_owned()
                })
        };
        body.append(&caption(&file_info, "row-title", true));
        let path_label = caption(&file.to_string_lossy(), "muted", true);
        path_label.set_selectable(true);
        body.append(&path_label);
        let theme = press(
            self.t("Тема окна Windows…", "Windows window theme…"),
            "secondary",
            Some("preferences-desktop-theme-symbolic"),
        );
        theme.set_sensitive(!self.launched.borrow().contains(&id));
        let target = dialog.downgrade();
        self.bind(&theme, move |ui| {
            if let Some(dialog) = target.upgrade() {
                dialog.close();
            }
            ui.window_theme(entry.clone());
        });
        body.append(&theme);
        dialog.present();
        name.grab_focus();
    }

    fn appearance_settings(self: &Rc<Self>) {
        let current = self.catalog.borrow().state.appearance.clone();
        let (dialog, body) =
            self.dialog(self.t("Оформление Vialexe", "Vialexe appearance"), 440, 250);
        let theme = gtk::DropDown::from_strings(&[
            self.t("Фирменная", "Signature"),
            self.t("Фиолетовая", "Violet"),
        ]);
        theme.set_selected(u32::from(current.violet));
        let custom = gtk::CheckButton::with_label(self.t("Свой акцент", "Custom accent"));
        custom.set_active(current.accent.is_some());
        let picker = appearance::color_picker(current.accent.as_deref().unwrap_or("#c7b7ff"));
        custom
            .bind_property("active", &picker, "sensitive")
            .sync_create()
            .build();
        let accent = row(12);
        accent.append(&custom);
        accent.append(&picker);
        let animations = gtk::CheckButton::with_label(self.t("Анимации", "Animations"));
        animations.set_active(current.animations);
        let save = press(self.t("Применить", "Apply"), "primary", None);
        body.append(&caption(
            self.t("Тема лаунчера", "Launcher theme"),
            "row-title",
            false,
        ));
        body.append(&theme);
        body.append(&accent);
        body.append(&animations);
        body.append(&save);
        let target = dialog.downgrade();
        self.bind(&save, move |ui| {
            let result = ui.catalog.borrow_mut().update(|state| {
                state.appearance = Appearance {
                    violet: theme.selected() == 1,
                    accent: custom
                        .is_active()
                        .then(|| appearance::color_string(picker.rgba())),
                    animations: animations.is_active(),
                };
            });
            if let Some(dialog) = target.upgrade() {
                dialog.close();
            }
            match result {
                Ok(()) => ui.apply_appearance(),
                Err(error) => ui.notice(
                    ui.t(
                        "Не удалось сохранить оформление",
                        "Could not save appearance",
                    ),
                    &error.to_string(),
                ),
            }
        });
        dialog.present();
    }

    fn apply_appearance(&self) {
        let current = self.catalog.borrow().state.appearance.clone();
        self.appearance_css
            .load_from_data(&appearance::stylesheet(&current));
        let motion = current.animations
            && gtk::Settings::default().is_none_or(|settings| settings.is_gtk_enable_animations());
        self.motion.set(motion);
        self.setup.artwork.set_motion(motion);
        if motion {
            self.window.add_css_class("motion");
        } else {
            self.window.remove_css_class("motion");
        }
        self.screen
            .set_transition_duration(if motion { 220 } else { 0 });
        if let Some(main) = self.main.borrow().as_ref() {
            main.artwork.set_motion(motion);
            main.pages
                .set_transition_duration(if motion { 190 } else { 0 });
        }
    }

    fn window_theme(self: &Rc<Self>, entry: Entry) {
        let (dialog, body) = self.dialog(
            self.t("Тема окна Windows", "Windows window theme"),
            525,
            240,
        );
        let choices = gtk::DropDown::from_strings(&[
            self.t(
                "Выбрать в Wine Configuration",
                "Choose in Wine Configuration",
            ),
            self.t("Графит", "Graphite"),
            self.t("Индиго", "Indigo"),
            self.t("Морская волна", "Teal"),
            self.t("Янтарь", "Amber"),
            self.t("Свой цвет", "Custom color"),
        ]);
        let picker = appearance::color_picker("#7954a4");
        picker.set_visible(false);
        let weak = picker.downgrade();
        choices.connect_selected_notify(move |choices| {
            if let Some(picker) = weak.upgrade() {
                picker.set_visible(choices.selected() == 5);
            }
        });
        body.append(&caption(
            self.t("Палитры меняют заголовок классического окна Wine. В Wine Configuration также можно установить свой .msstyles.",
                "Palettes change a classic Wine window title bar. Wine Configuration also supports custom .msstyles."),
            "muted", true));
        body.append(&choices);
        body.append(&picker);
        let open = press(
            self.t("Открыть настройки", "Open configuration"),
            "primary",
            None,
        );
        let error_label = caption("", "muted", true);
        error_label.set_visible(false);
        body.append(&open);
        body.append(&error_label);
        let target = dialog.downgrade();
        self.bind(&open, move |ui| {
            let color = match choices.selected() {
                1 => gdk::RGBA::parse("#292b32").ok(),
                2 => gdk::RGBA::parse("#493584").ok(),
                3 => gdk::RGBA::parse("#166b68").ok(),
                4 => gdk::RGBA::parse("#d09528").ok(),
                5 => Some(picker.rgba()),
                _ => None,
            };
            if let Some(color) = color {
                let prefix = ui.catalog.borrow().prefix(&entry);
                let path = prefix.join("Vialexe.theme");
                let result = appearance::write_window_palette(&path, color);
                if let Err(error) = result {
                    error_label.set_text(&error.to_string());
                    error_label.set_visible(true);
                    return;
                }
                ui.window
                    .clipboard()
                    .set_text(&appearance::clipboard_path(&path));
            }
            ui.configure_window(&entry, color.is_some());
            if let Some(dialog) = target.upgrade() {
                dialog.close();
            }
        });
        dialog.present();
    }

    fn image_detail(&self, image: Image) -> String {
        let subsystem = match image.subsystem {
            2 => self.t("Графическое приложение", "Graphical application"),
            3 => self.t("Консольное приложение", "Console application"),
            _ => self.t("Другая подсистема", "Other subsystem"),
        };
        format!("{} · {subsystem}", image.architecture())
    }

    fn configure_window(self: &Rc<Self>, entry: &Entry, generated: bool) {
        if self.launched.borrow().contains(&entry.id) || self.preparing.borrow().is_some() {
            self.notice(
                self.t(
                    "Дождитесь завершения текущей операции",
                    "Wait for the current operation",
                ),
                "",
            );
            return;
        }
        let id = entry.id;
        let kind = entry.kind;
        let prefix = self.catalog.borrow().prefix(entry);
        let runtime = self.runtime.clone();
        let (sender, receiver) = mpsc::channel();
        self.launched.borrow_mut().insert(id);
        self.refresh_lists();
        self.notice(
            self.t("Настройка темы окна Windows", "Windows window theme"),
            if generated {
                self.t(
                    "Путь к палитре скопирован. Откройте Desktop Integration → (Без темы) → Установить тему, вставьте путь и нажмите «Применить».",
                    "Palette path copied. Open Desktop Integration → (No Theme) → Install theme, paste the path, and click Apply.",
                )
            } else {
                self.t(
                    "В Wine Configuration откройте Desktop Integration. Выберите тему или установите свой файл .msstyles.",
                    "In Wine Configuration, open Desktop Integration. Choose a theme or install an .msstyles file.",
                )
            },
        );
        thread::spawn(move || {
            let result = (|| -> anyhow::Result<()> {
                if !runtime.ready(kind) {
                    runtime.prepare(kind, &AtomicBool::new(false), |_, _| {})?;
                }
                let status = runtime.configure_window(kind, &prefix)?;
                anyhow::ensure!(status.success(), "winecfg: {status}");
                Ok(())
            })();
            let _ = sender.send(result);
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(150), move || {
            let Some(ui) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => Err(anyhow::anyhow!("winecfg")),
            };
            ui.launched.borrow_mut().remove(&id);
            if let Err(error) = result {
                ui.notice(
                    ui.t(
                        "Не удалось открыть настройки темы",
                        "Could not open theme settings",
                    ),
                    &format!("{error:#}"),
                );
            }
            ui.refresh_lists();
            if !ui.window.is_visible() && ui.launched.borrow().is_empty() {
                ui.window.close();
            }
            glib::ControlFlow::Break
        });
    }

    fn refresh_library(self: &Rc<Self>) {
        let current = self.main.borrow();
        let Some(main) = current.as_ref() else {
            return;
        };
        clear(&main.library);
        let catalog = self.catalog.borrow();
        let query = main.library_search.text().trim().to_lowercase();
        let kind = match main.library_kind.selected() {
            1 => Some(Kind::App),
            2 => Some(Kind::Game),
            _ => None,
        };
        let mut entries: Vec<_> = catalog
            .state
            .entries
            .iter()
            .rev()
            .filter(|entry| {
                kind.is_none_or(|kind| entry.kind == kind)
                    && (!main.library_favorites.is_active() || entry.favorite)
                    && entry.matches_search(&query)
            })
            .collect();
        entries.sort_by_key(|entry| !entry.favorite);
        if entries.is_empty() {
            let message = if catalog.state.entries.is_empty() {
                self.t(
                    "Добавленные программы и игры появятся здесь.",
                    "Your apps and games appear here.",
                )
            } else {
                self.t(
                    "Ничего не найдено. Измените поиск или фильтры.",
                    "No matches. Change your search or filters.",
                )
            };
            main.library.append(&empty("view-grid-symbolic", message));
        }
        for entry in entries {
            let detail = format!(
                "{} · {}",
                self.t(
                    if entry.kind == Kind::Game {
                        "Игра"
                    } else {
                        "Приложение"
                    },
                    if entry.kind == Kind::Game {
                        "Game"
                    } else {
                        "App"
                    }
                ),
                entry.kind.engine()
            );
            let row = item_row(
                if entry.kind == Kind::Game {
                    "input-gaming-symbolic"
                } else {
                    "application-x-executable-symbolic"
                },
                entry.display_name(),
                &detail,
            );
            let action = if self.launched.borrow().contains(&entry.id) {
                let running = press(self.t("Выполняется", "Running"), "quiet", None);
                running.set_sensitive(false);
                running
            } else if let Some(file) = entry.executable.as_ref().filter(|path| path.is_file()) {
                let launch = press(
                    self.t("Запустить", "Launch"),
                    "secondary",
                    Some("media-playback-start-symbolic"),
                );
                let request = Request {
                    entry: entry.clone(),
                    file: file.clone(),
                    find_program: false,
                };
                self.bind(&launch, move |ui| ui.request(request.clone()));
                launch
            } else {
                let browse = press(
                    self.t("Найти .exe", "Find .exe"),
                    "secondary",
                    Some("system-search-symbolic"),
                );
                let entry = entry.clone();
                self.bind(&browse, move |ui| ui.find_or_choose(entry.clone()));
                browse
            };
            let id = entry.id;
            let favorite = press(
                if entry.favorite { "★" } else { "☆" },
                if entry.favorite { "favorite" } else { "quiet" },
                None,
            );
            favorite.set_tooltip_text(Some(if entry.favorite {
                self.t("Убрать из избранного", "Remove from favorites")
            } else {
                self.t("Добавить в избранное", "Add to favorites")
            }));
            self.bind(&favorite, move |ui| {
                ui.update_entry(id, |entry| {
                    entry.favorite = !entry.favorite;
                })
            });
            let edit = press("", "quiet", Some("emblem-system-symbolic"));
            edit.set_tooltip_text(Some(self.t("Настройки записи", "Entry settings")));
            self.bind(&edit, move |ui| ui.entry_settings(id));
            row.append(&favorite);
            row.append(&edit);
            row.append(&action);
            main.library.append(&row);
        }
    }

    fn refresh_lists(self: &Rc<Self>) {
        self.refresh_library();
        let current = self.main.borrow();
        let Some(main) = current.as_ref() else {
            return;
        };
        for list in [&main.history, &main.recent] {
            clear(list);
        }
        let catalog = self.catalog.borrow();
        if catalog.state.history.is_empty() {
            for list in [&main.history, &main.recent] {
                list.append(&empty(
                    "document-open-recent-symbolic",
                    self.t(
                        "Здесь появятся файлы, которые вы запускали.",
                        "Files you launch appear here.",
                    ),
                ));
            }
        }
        for (index, record) in catalog.state.history.iter().enumerate() {
            let Some(entry) = catalog
                .state
                .entries
                .iter()
                .find(|item| item.id == record.entry)
            else {
                continue;
            };
            let name = record
                .file
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let detail = match record.exit_code {
                Some(0 | 105 | 194) => self.t("Завершён", "Finished").to_owned(),
                Some(code) => format!("{} {code}", self.t("Код выхода", "Exit code")),
                None => self.t("Передан движку", "Sent to runner").to_owned(),
            };
            for list in [&main.history, &main.recent]
                .into_iter()
                .take(if index < 3 { 2 } else { 1 })
            {
                let row = item_row(
                    "application-x-executable-symbolic",
                    &name,
                    &format!("{} · {detail}", entry.kind.engine()),
                );
                row.set_tooltip_text(Some(&record.file.to_string_lossy()));
                let log = press(self.t("Журнал", "Log"), "quiet", None);
                let id = record.id;
                self.bind(&log, move |ui| ui.show_log(id));
                let play = press(self.t("Открыть снова", "Run again"), "secondary", None);
                let exists = record.file.is_file();
                let available = exists && !self.launched.borrow().contains(&entry.id);
                play.set_sensitive(available);
                if !exists {
                    play.set_tooltip_text(Some(
                        self.t("Файл больше недоступен", "File is unavailable"),
                    ));
                }
                let request = Request {
                    entry: entry.clone(),
                    file: record.file.clone(),
                    find_program: entry.executable.is_none(),
                };
                self.bind(&play, move |ui| ui.request(request.clone()));
                row.append(&log);
                row.append(&play);
                list.append(&row);
            }
        }
    }

    fn find_or_choose(self: &Rc<Self>, entry: Entry) {
        let drive = self.catalog.borrow().drive(&entry);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let _ = sender.send(discovery::scan(&drive));
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(100), move || {
            let Some(ui) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match receiver.try_recv() {
                Ok(files) if files.is_empty() => ui.choose(entry.kind, Some(entry.clone())),
                Ok(files) => ui.candidates(entry.clone(), files),
                Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => (),
            }
            glib::ControlFlow::Break
        });
    }

    fn dialog(&self, title: &str, width: i32, height: i32) -> (gtk::Window, gtk::Box) {
        let dialog = gtk::Window::builder()
            .title(title)
            .transient_for(&self.window)
            .modal(true)
            .destroy_with_parent(true)
            .default_width(width)
            .default_height(height)
            .build();
        dialog.add_css_class("vialexe");
        if self.motion.get() {
            dialog.add_css_class("motion");
        }
        dialog.set_titlebar(Some(&gtk::HeaderBar::new()));
        let body = column(12);
        body.add_css_class("dialog-body");
        dialog.set_child(Some(&body));
        let keys = gtk::EventControllerKey::new();
        let weak = dialog.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(dialog) = weak.upgrade() {
                    dialog.close();
                }
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        });
        dialog.add_controller(keys);
        (dialog, body)
    }

    fn show_log(&self, id: Uuid) {
        let (dialog, body) = self.dialog(self.t("Журнал запуска", "Launch log"), 690, 380);
        let scroll = gtk::ScrolledWindow::builder().vexpand(true).build();
        let view = gtk::TextView::builder()
            .editable(false)
            .monospace(true)
            .wrap_mode(gtk::WrapMode::WordChar)
            .left_margin(12)
            .right_margin(12)
            .top_margin(12)
            .build();
        let log = read_log(&self.catalog.borrow().journal(id));
        view.buffer().set_text(if log.is_empty() {
            self.t("Записей пока нет.", "No log entries yet.")
        } else {
            &log
        });
        let copy = press(
            self.t("Копировать журнал", "Copy log"),
            "secondary",
            Some("edit-copy-symbolic"),
        );
        copy.set_sensitive(!log.is_empty());
        copy.connect_clicked(move |button| button.clipboard().set_text(&log));
        scroll.set_child(Some(&view));
        body.append(&scroll);
        body.append(&copy);
        dialog.present();
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        gtk::style_context_remove_provider_for_display(
            &gtk::prelude::WidgetExt::display(&self.window),
            &self.appearance_css,
        );
    }
}

impl Setup {
    fn new() -> Self {
        let page = row(32);
        page.set_halign(gtk::Align::Center);
        page.set_valign(gtk::Align::Center);
        page.add_css_class("setup-card");
        let copy = column(13);
        copy.set_width_request(350);
        copy.set_valign(gtk::Align::Center);
        let title = caption("", "page-title", true);
        let subtitle = caption("", "row-title", true);
        let language = gtk::DropDown::from_strings(&["Русский", "English"]);
        let note = caption("", "muted", true);
        let description = caption("", "setup-progress-label", true);
        description.set_visible(false);
        let progress = gtk::ProgressBar::new();
        progress.set_visible(false);
        let start = press("", "primary", Some("go-next-symbolic"));
        let cancel = press("", "secondary", None);
        cancel.set_visible(false);
        for widget in [
            title.upcast_ref(),
            subtitle.upcast_ref(),
            language.upcast_ref::<gtk::Widget>(),
            note.upcast_ref(),
            description.upcast_ref(),
            progress.upcast_ref(),
            start.upcast_ref(),
            cancel.upcast_ref(),
        ] {
            copy.append(widget);
        }
        page.append(&copy);
        let artwork = graphics::Artwork::new(true);
        page.append(&artwork.view);
        Self {
            page,
            title,
            subtitle,
            language,
            note,
            description,
            progress,
            start,
            cancel,
            artwork,
        }
    }
}

impl Workspace {
    fn new(ui: &Rc<Ui>) -> Self {
        let root = row(0);
        let sidebar = column(6);
        sidebar.set_width_request(179);
        sidebar.add_css_class("sidebar");
        let navigation = [
            (
                nav(ui.t("Запуск", "Launch"), "media-playback-start-symbolic"),
                "launch",
            ),
            (
                nav(ui.t("Библиотека", "Library"), "view-grid-symbolic"),
                "library",
            ),
            (
                nav(ui.t("История", "History"), "document-open-recent-symbolic"),
                "history",
            ),
        ];
        for (item, page) in &navigation {
            let page = *page;
            ui.bind(item, move |ui| ui.switch(page));
            sidebar.append(item);
        }
        let spacer = column(0);
        spacer.set_vexpand(true);
        sidebar.append(&spacer);
        let appearance = nav(
            ui.t("Оформление", "Appearance"),
            "preferences-desktop-theme-symbolic",
        );
        ui.bind(&appearance, |ui| ui.appearance_settings());
        sidebar.append(&appearance);
        let runtime = column(4);
        runtime.add_css_class("runtime-state");
        runtime.append(&caption("Wine · Proton", "runtime-label", false));
        runtime.append(&caption(
            ui.t(
                "Отдельная среда для каждого файла",
                "A separate environment for each file",
            ),
            "muted",
            true,
        ));
        sidebar.append(&runtime);
        root.append(&sidebar);

        let pages = gtk::Stack::builder()
            .vhomogeneous(false)
            .transition_type(gtk::StackTransitionType::SlideLeftRight)
            .transition_duration(160)
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .hexpand(true)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_width(true)
            .build();
        let content = column(19);
        content.add_css_class("content");
        scroller.set_child(Some(&content));
        root.append(&scroller);

        let notice = row(12);
        notice.add_css_class("notice");
        let words = column(4);
        words.set_hexpand(true);
        let status = caption("", "row-title", true);
        let detail = caption("", "muted", true);
        words.append(&status);
        words.append(&detail);
        notice.append(&words);
        let notice_actions = row(6);
        notice.append(&notice_actions);
        let dismiss = press("", "quiet", Some("window-close-symbolic"));
        dismiss.set_tooltip_text(Some(ui.t("Закрыть уведомление", "Dismiss notification")));
        let weak = notice.downgrade();
        dismiss.connect_clicked(move |_| {
            if let Some(notice) = weak.upgrade() {
                notice.set_visible(false);
            }
        });
        notice.append(&dismiss);
        notice.set_visible(false);
        content.append(&notice);
        content.append(&pages);

        let launch = page(
            ui.t("Запуск Windows-программ", "Run Windows software"),
            ui.t("Приложения и игры в Linux", "Apps and games on Linux"),
        );
        let hero = row(14);
        hero.add_css_class("hero");
        let copy = column(8);
        copy.add_css_class("hero-copy");
        copy.set_valign(gtk::Align::Center);
        copy.append(&caption(
            ui.t("Что запускаем?", "What are you opening?"),
            "hero-title",
            true,
        ));
        copy.append(&caption(
            ui.t("Выберите .exe или .msi", "Choose an .exe or .msi file"),
            "muted",
            true,
        ));
        let actions = row(9);
        actions.add_css_class("hero-actions");
        let add_app = press(
            ui.t("Приложение", "App"),
            "primary",
            Some("list-add-symbolic"),
        );
        let add_game = press(ui.t("Игра", "Game"), "secondary", Some("list-add-symbolic"));
        ui.bind(&add_app, |ui| ui.choose(Kind::App, None));
        ui.bind(&add_game, |ui| ui.choose(Kind::Game, None));
        actions.append(&add_app);
        actions.append(&add_game);
        copy.append(&actions);
        copy.append(&caption(
            ui.t(
                "Или перетащите файл сюда для запуска через Wine.",
                "Or drop a file here to open it with Wine.",
            ),
            "drop-caption",
            true,
        ));
        hero.append(&copy);
        let artwork = graphics::Artwork::new(false);
        hero.append(&artwork.view);
        let drag = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
        let weak_hero = hero.downgrade();
        drag.connect_enter(move |_, _, _| {
            if let Some(hero) = weak_hero.upgrade() {
                hero.add_css_class("dragging");
            }
            gdk::DragAction::COPY
        });
        let weak_hero = hero.downgrade();
        drag.connect_leave(move |_| {
            if let Some(hero) = weak_hero.upgrade() {
                hero.remove_css_class("dragging");
            }
        });
        let weak = Rc::downgrade(ui);
        let weak_hero = hero.downgrade();
        drag.connect_drop(move |_, value, _, _| {
            if let Some(hero) = weak_hero.upgrade() {
                hero.remove_css_class("dragging");
            }
            let (Some(ui), Ok(files)) = (weak.upgrade(), value.get::<gdk::FileList>()) else {
                return false;
            };
            if let [file] = files.files().as_slice() {
                ui.open_file(file.path(), Kind::App);
                true
            } else {
                ui.invalid_selection();
                false
            }
        });
        hero.add_controller(drag);
        launch.append(&hero);
        let strip = column(10);
        strip.append(&caption(
            ui.t("НЕДАВНИЕ ФАЙЛЫ", "RECENT FILES"),
            "section-label",
            false,
        ));
        let recent = collection();
        strip.append(&recent);
        launch.append(&strip);
        pages.add_named(&launch, Some("launch"));

        let library = collection();
        let library_page = page(
            ui.t("Библиотека", "Library"),
            ui.t(
                "Запускайте установленные программы и игры отсюда.",
                "Open your installed apps and games here.",
            ),
        );
        let library_search = gtk::SearchEntry::builder()
            .placeholder_text(ui.t("Поиск по названию или файлу", "Search by name or file"))
            .hexpand(true)
            .build();
        let library_kind = gtk::DropDown::from_strings(&[
            ui.t("Все", "All"),
            ui.t("Приложения", "Apps"),
            ui.t("Игры", "Games"),
        ]);
        let library_favorites = gtk::ToggleButton::with_label(ui.t("Избранное", "Favorites"));
        library_favorites.add_css_class("secondary");
        let filters = row(8);
        filters.add_css_class("library-filters");
        filters.append(&library_search);
        filters.append(&library_kind);
        filters.append(&library_favorites);
        let weak = Rc::downgrade(ui);
        library_search.connect_search_changed(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.refresh_library();
            }
        });
        let weak = Rc::downgrade(ui);
        library_kind.connect_selected_notify(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.refresh_library();
            }
        });
        let weak = Rc::downgrade(ui);
        library_favorites.connect_toggled(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.refresh_library();
            }
        });
        library_page.append(&filters);
        library_page.append(&library);
        pages.add_named(&library_page, Some("library"));
        let history = collection();
        let history_page = page(
            ui.t("История запусков", "Launch history"),
            ui.t(
                "Недавние файлы и результаты их запуска.",
                "Recent files and launch results.",
            ),
        );
        history_page.append(&history);
        pages.add_named(&history_page, Some("history"));
        Self {
            _root: root,
            pages,
            navigation,
            notice,
            status,
            detail,
            notice_actions,
            library,
            library_search,
            library_kind,
            library_favorites,
            history,
            recent,
            add_app,
            add_game,
            artwork,
        }
    }
}

fn header() -> gtk::HeaderBar {
    let header = gtk::HeaderBar::new();
    header.set_title_widget(Some(&row(0)));
    let brand = row(11);
    brand.add_css_class("brand");
    let mark = gtk::DrawingArea::builder()
        .content_width(26)
        .content_height(26)
        .valign(gtk::Align::Center)
        .build();
    mark.set_draw_func(|_, context, w, h| graphics::mark(context, f64::from(w), f64::from(h)));
    brand.append(&mark);
    brand.append(&caption("VIALEXE", "wordmark", false));
    header.pack_start(&brand);
    header
}

fn page(title: &str, subtitle: &str) -> gtk::Box {
    let page = column(24);
    let heading = column(6);
    heading.append(&caption(title, "page-title", true));
    heading.append(&caption(subtitle, "page-description", true));
    page.append(&heading);
    page
}

fn collection() -> gtk::Box {
    let collection = column(0);
    collection.add_css_class("collection");
    collection
}

fn empty(glyph: &str, description: &str) -> gtk::Box {
    let row = row(13);
    row.add_css_class("collection-row");
    row.append(&tile(glyph));
    row.append(&caption(description, "muted", true));
    row
}

fn item_row(glyph: &str, title: &str, description: &str) -> gtk::Box {
    let row = row(13);
    row.add_css_class("collection-row");
    row.append(&tile(glyph));
    let copy = column(4);
    copy.set_hexpand(true);
    copy.set_valign(gtk::Align::Center);
    for (text, class) in [(title, "row-title"), (description, "muted")] {
        let label = caption(text, class, false);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        copy.append(&label);
    }
    row.append(&copy);
    row
}

fn tile(glyph: &str) -> gtk::Box {
    let tile = row(0);
    tile.add_css_class("icon-tile");
    tile.set_valign(gtk::Align::Center);
    tile.append(&icon(glyph));
    tile
}

fn nav(title: &str, glyph: &str) -> gtk::Button {
    let item = press(title, "nav", Some(glyph));
    item.child().unwrap().set_halign(gtk::Align::Start);
    item
}

fn caption(text: &str, class: &str, wrap: bool) -> gtk::Label {
    let label = gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .wrap(wrap)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build();
    label.add_css_class(class);
    label
}

fn icon(name: &str) -> gtk::Image {
    let image = gtk::Image::from_icon_name(name);
    image.set_pixel_size(16);
    image
}

fn press(text: &str, class: &str, glyph: Option<&str>) -> gtk::Button {
    let press = gtk::Button::new();
    press.add_css_class(class);
    press.set_valign(gtk::Align::Center);
    if let Some(glyph) = glyph {
        let copy = row(8);
        copy.set_halign(gtk::Align::Center);
        copy.append(&icon(glyph));
        if !text.is_empty() {
            copy.append(&caption(text, "button-label", false));
        }
        press.set_child(Some(&copy));
    } else {
        press.set_label(text);
    }
    press
}

fn column(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Vertical, spacing)
}
fn row(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}
fn clear(view: &gtk::Box) {
    while let Some(child) = view.first_child() {
        view.remove(&child);
    }
}

fn read_log(file: &Path) -> String {
    let mut bytes = Vec::new();
    if let Ok(mut file) = File::open(file) {
        if let Ok(length) = file.seek(SeekFrom::End(0)) {
            if file
                .seek(SeekFrom::Start(length.saturating_sub(32768)))
                .is_ok()
            {
                let _ = file.take(32768).read_to_end(&mut bytes);
            }
        }
    }
    String::from_utf8_lossy(&bytes).replace('\0', "�")
}
