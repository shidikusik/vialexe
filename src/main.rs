mod appearance;
mod graphics;
mod ui;

use gtk::{gio, glib, prelude::*};
use std::{cell::RefCell, rc::Rc};
use vialexe::APP_ID;

fn main() -> glib::ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--version")
    {
        println!("Vialexe {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    let application = gtk::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    let window = Rc::new(RefCell::new(None::<Rc<ui::Ui>>));
    application.connect_startup(|_| {
        let style = gtk::CssProvider::new();
        style.load_from_data(include_str!("theme.css"));
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &style,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        gtk::Window::set_default_icon_name(APP_ID);
    });
    let active = window.clone();
    application.connect_activate(move |app| show(app, &active).present());
    application.connect_open(move |app, files, _| {
        let ui = show(app, &window);
        ui.present();
        if let [file] = files {
            ui.open_file(file.path(), vialexe::catalog::Kind::App);
        } else {
            ui.invalid_selection();
        }
    });
    application.run()
}

fn show(app: &gtk::Application, window: &RefCell<Option<Rc<ui::Ui>>>) -> Rc<ui::Ui> {
    let mut active = window.borrow_mut();
    if active.as_ref().is_none_or(|ui| ui.closed()) {
        *active = Some(ui::Ui::new(app));
    }
    active.as_ref().unwrap().clone()
}
