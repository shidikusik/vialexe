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

В **Библиотеке** нажмите **Ctrl+F**, чтобы найти запись по названию или пути к файлу. Можно отфильтровать игры и приложения, закрепить избранное и переименовать запись через кнопку с шестерёнкой. Там же видны архитектура и тип EXE, если заголовок удалось прочитать.

### Оформление лаунчера

В разделе **Оформление** можно переключиться с фирменной монохромной темы на фиолетовую, выбрать акцентный цвет или отключить анимации.

### Тема окна приложения или игры

1. Закройте приложение или игру. В **Библиотеке** откройте настройки нужной записи через шестерёнку.
2. Откройте **Тема окна Windows…** и выберите графит, индиго, морскую волну, янтарь или свой цвет.
3. В Wine Configuration откройте **Интеграция с рабочим столом** (Desktop Integration), выберите **Без темы**, нажмите **Установить тему** и вставьте скопированный путь к палитре `.theme`. Нажмите **Применить** и заново запустите приложение или игру.

Чтобы использовать визуальный стиль `.msstyles`, выберите **Выбрать в Wine Configuration** и установите свой файл на той же вкладке.

Тема сохраняется в отдельной среде записи Wine или Proton. Она применяется к элементам, которые рисует Windows-совместимый движок. Рамка, которую рисует оконный менеджер Linux, настраивается в самом окружении рабочего стола. Игры с собственной рамкой или полноэкранным режимом могут игнорировать тему. Для окон, которые Wine может рисовать сам, можно попробовать виртуальный рабочий стол на вкладке **Графика**, если этот режим доступен в выбранном движке.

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

Press **Ctrl+F** to search the Library. Use the gear next to an entry to rename it, see EXE details, or open **Windows window theme…**. Choose a preset or custom title-bar color. In Wine Configuration, open **Desktop Integration**, select **No Theme**, then choose **Install theme** and paste the copied palette path. Custom `.msstyles` files can also be installed from this tab. The theme applies to Wine-drawn controls in that entry's environment. Linux window-manager frames follow your desktop settings.

Use **Appearance** to switch between the signature and violet launcher themes, choose an accent, or turn off animations.

Install the **x86‑64 Flatpak** and open Vialexe from your app menu. [Download the latest release](https://github.com/shidikusik/vialexe/releases/latest)

Идея проекта — [@shidikusik](https://github.com/shidikusik).
