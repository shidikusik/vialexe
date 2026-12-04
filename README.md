<div align="center">
  <img src="packaging/icon.png" alt="Логотип Vialexe" width="64">
  <h1>Vialexe</h1>
  <p>Программы и игры Windows в Linux</p>
  <p><strong><a href="https://github.com/shidikusik/vialexe/releases/latest">Скачать Flatpak</a></strong> · <a href="#первый-запуск">Первый запуск</a> · <a href="#english">English</a></p>
</div>

![Главное окно Vialexe с кнопками «Приложение» и «Игра»](docs/launcher.png)

## Первый запуск

1. Установите Flatpak из репозитория своего дистрибутива и скачайте пакет Vialexe. [Инструкции по дистрибутивам](https://flatpak.org/setup/) · [Релизы Vialexe](https://github.com/shidikusik/vialexe/releases)
2. Откройте скачанный пакет в менеджере приложений или установите его из терминала.

```sh
flatpak install --user ./Vialexe-0.1.0-x86_64.flatpak
flatpak run io.github.shidikusik.Vialexe
```

3. Выберите русский или английский. Мастер сам скачает Wine, Mono и Gecko. Для первой загрузки требуется интернет и около 255 МиБ трафика.

| Что открыть | Действие |
| --- | --- |
| Приложение или установщик | Нажмите **+ Приложение** и выберите файл. Vialexe запустит его через Wine. |
| Игру или её установщик | Нажмите **+ Игра**. При первом запуске umu скачает GE‑Proton и Steam Linux Runtime. |
| Уже установленную программу | Откройте **Библиотеку**. После установки Vialexe ищет новые EXE и ярлыки в среде Windows. Если подходящих файлов несколько, можно выбрать нужный. |

Сборка рассчитана на **Linux x86‑64 с Flatpak**. Windows-программы могут требовать собственные библиотеки, а совместимость игр зависит в том числе от их античита.

<details>
  <summary>Экран настройки</summary>
  <p><img src="docs/setup.png" alt="Первый запуск Vialexe с выбором языка и анимированным флаконом"></p>
</details>

## Сборка из исходников

Для сборки нужны Rust 1.90+, Cargo и пакет разработки GTK 4.10 или новее (`gtk4-devel` на Fedora, `libgtk-4-dev` на Ubuntu, `gtk4` на Arch). Для упаковки нужен Flatpak. [Документация GTK для Rust](https://gtk-rs.org/gtk4-rs/stable/latest/book/)

```sh
cargo build --release --locked
sh packaging/build-flatpak.sh target/release/vialexe Vialexe-0.1.0-x86_64.flatpak
```

Нативный интерфейс написан на Rust и GTK 4. Wine загружается с проверкой SHA‑256. [Wine](https://github.com/Kron4ek/Wine-Builds/releases/tag/11.0) · [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) · [GE-Proton](https://github.com/GloriousEggroll/proton-ge-custom)

## English

Vialexe is a native GTK launcher for Windows software on Linux. Choose **+ App** for Wine or **+ Game** for Proton. First-run setup installs Wine and its basics automatically. After installation, Vialexe looks for the new executable and saves it to your Library.

Install the **x86‑64 Flatpak** and open Vialexe from your app menu. [Download the latest release](https://github.com/shidikusik/vialexe/releases/latest)

Идея проекта — [@shidikusik](https://github.com/shidikusik).
