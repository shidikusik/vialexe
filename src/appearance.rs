use gtk::gdk;
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;
use vialexe::catalog::Appearance;

pub fn color_picker(initial: &str) -> gtk::ColorDialogButton {
    let dialog = gtk::ColorDialog::builder().with_alpha(false).build();
    let button = gtk::ColorDialogButton::new(Some(dialog));
    button.set_rgba(&gdk::RGBA::parse(initial).unwrap_or(gdk::RGBA::WHITE));
    button
}

pub fn color_string(color: gdk::RGBA) -> String {
    let [r, g, b] = rgb(color);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn rgb(color: gdk::RGBA) -> [u8; 3] {
    [color.red(), color.green(), color.blue()].map(|value| (value * 255.0).round() as u8)
}

fn foreground(color: gdk::RGBA) -> &'static str {
    let [r, g, b] = [color.red(), color.green(), color.blue()].map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    });
    if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 {
        "#000000"
    } else {
        "#ffffff"
    }
}

pub fn stylesheet(settings: &Appearance) -> String {
    let palette = if settings.violet {
        "
        .vialexe { background-color: #12131b; color: #eeedf7; }
        .vialexe headerbar, .vialexe .sidebar { background-color: #171923; border-color: #323548; }
        .vialexe .hero { background-image: linear-gradient(to right, #28233c, #171328); border-color: #47405f; border-radius: 15px; }
        .vialexe .hero.dragging { border-color: #baa7ff; }
        .vialexe .collection, .vialexe searchentry { background-color: #191b26; border-color: #323548; border-radius: 8px; }
        .vialexe .collection-row + .collection-row { border-color: #323548; }
        .vialexe button { border-radius: 8px; }
        .vialexe button.secondary, .vialexe .library-filters button { background-color: #232638; border-color: #42465e; }
        .vialexe button.secondary:hover, .vialexe .library-filters button:hover { background-color: #323548; }
        .vialexe button.nav.selected, .vialexe .library-filters button:checked { background-color: #30294a; }
        "
    } else {
        ""
    };
    let accent = settings
        .accent
        .as_deref()
        .or(settings.violet.then_some("#c7b7ff"));
    let Some(accent) = accent.and_then(|value| gdk::RGBA::parse(value).ok()) else {
        return palette.to_owned();
    };
    let ink = foreground(accent);
    let accent = color_string(accent);
    format!(
        "{palette}
        .vialexe button.primary {{ background-color: {accent}; border-color: {accent}; color: {ink}; }}
        .vialexe button.primary:hover {{ background-color: shade({accent}, 1.12); }}
        .vialexe button.primary:focus-visible {{ outline-color: {ink}; }}
        .vialexe button.nav.selected {{ border-left-color: {accent}; }}
        .vialexe .library-filters button:checked, .vialexe searchentry:focus-within {{ border-color: {accent}; }}
        .vialexe progressbar progress {{ background-color: {accent}; }}
        "
    )
}

fn window_palette(accent: gdk::RGBA) -> String {
    let registry_color = |color| {
        let [r, g, b] = rgb(color);
        format!("{r} {g} {b}")
    };
    let text = registry_color(gdk::RGBA::parse(foreground(accent)).unwrap());
    let fill = registry_color(accent);
    format!(
        "[Theme]\r\nDisplayName=Vialexe\r\n\r\n[Control Panel\\Colors]\r\n\
         ActiveTitle={fill}\r\nGradientActiveTitle={fill}\r\nTitleText={text}\r\n\
         InactiveTitle=55 55 60\r\nGradientInactiveTitle=55 55 60\r\nInactiveTitleText=225 225 229\r\n"
    )
}

pub fn write_window_palette(path: &Path, color: gdk::RGBA) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("Missing theme directory"))?;
    fs::create_dir_all(parent)?;
    let mut file = NamedTempFile::new_in(parent)?;
    file.write_all(window_palette(color).as_bytes())?;
    file.persist(path)?;
    Ok(())
}

pub fn clipboard_path(path: &Path) -> String {
    format!("Z:{}", path.to_string_lossy().replace('/', "\\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_palette_uses_readable_title_colors() {
        let dark = window_palette(gdk::RGBA::parse("#292b32").unwrap());
        assert!(dark.contains("[Control Panel\\Colors]"));
        assert!(dark.contains("ActiveTitle=41 43 50"));
        assert!(dark.contains("TitleText=255 255 255"));
        let light = window_palette(gdk::RGBA::WHITE);
        assert!(light.contains("TitleText=0 0 0"));
    }
}
