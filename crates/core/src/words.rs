//! Every text of the window, the menus and the messages, in English and in Russian.
//! The overlay itself has no words to translate: CPU, GPU and FPS are the same everywhere.
use crate::config::{Place, View};
use serde::{Deserialize, Serialize};
use std::fmt::Display;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// The language of the system, if there are words for it.
    #[default]
    Auto,
    En,
    Ru,
}
impl Language {
    pub const ALL: [Language; 3] = [Language::Auto, Language::En, Language::Ru];
    /// `system`: the language of the system as a code, such as "ru" or "en_US.UTF-8".
    pub fn words(self, system: &str) -> &'static Words {
        match self {
            Language::En => &EN,
            Language::Ru => &RU,
            Language::Auto => Words::of(system),
        }
    }
}

/// Puts `args` in place of each `{}` of `text`, in turn.
pub fn fill(text: &str, args: &[&dyn Display]) -> String {
    let (mut out, mut rest, mut args) = (String::new(), text, args.iter());
    while let Some(at) = rest.find("{}") {
        out += &rest[..at];
        if let Some(a) = args.next() {
            out += &a.to_string();
        }
        rest = &rest[at + 2..];
    }
    out + rest
}

macro_rules! words {
    ($($name:ident: $en:literal, $ru:literal;)*) => {
        pub struct Words { $(pub $name: &'static str,)* }
        pub const EN: Words = Words { $($name: $en,)* };
        pub const RU: Words = Words { $($name: $ru,)* };
        #[cfg(test)]
        const ALL: &[(&str, &str, &str)] = &[$((stringify!($name), $en, $ru),)*];
    };
}

words! {
    code: "en", "ru";

    // the top of the window
    window_title: "Minitoring settings", "Настройки Minitoring";
    minimize: "Minimize", "Свернуть";
    close: "Close", "Закрыть";
    overlay: "Overlay", "Оверлей";
    show_overlay: "Show overlay", "Показывать оверлей";
    on_appears: "On · appears", "Включён · появляется";
    only_in_games: "only in games", "только в играх";
    on_shown: "On · shown", "Включён · виден";
    everywhere: "everywhere", "везде";
    hidden: "Hidden", "Скрыт";
    hidden_key: "Hidden · {} shows it", "Скрыт · {} покажет его";
    tab_look: "Look", "Внешний вид";
    tab_games: "Games", "Игры";
    tab_general: "General", "Общие";

    // the look page
    preview: "Preview · sample numbers", "Предпросмотр · числа для примера";
    preview_scaled: "Preview at {}% · sample numbers", "Предпросмотр в {}% · числа для примера";
    preview_empty: "Nothing is ticked for this view", "Для этого вида ничего не выбрано";
    preview_move: "Click to move the overlay here", "Нажми, чтобы перенести оверлей сюда";
    view: "View", "Вид";
    minimal: "Minimal", "Минимум";
    detailed: "Detailed", "Подробно";
    graph: "Graph", "График";
    shows: "{} shows", "«{}» показывает";
    reset: "Reset", "Сбросить";
    cpu_and_gpu: "CPU and GPU", "CPU и GPU";
    frames: "Frames", "Кадры";
    system: "System", "Система";
    temperature: "Temperature", "Температура";
    load: "Load", "Загрузка";
    power: "Power", "Потребление";
    busiest_core: "Busiest core", "Самое занятое ядро";
    clock: "Clock", "Частота";
    video_memory: "Video memory", "Видеопамять";
    low01: "0.1% low", "0.1% FPS";
    low1: "1% low", "1% FPS";
    frame_time: "Frame time", "Время кадра";
    frame_graph: "Frame time graph", "График времени кадра";
    memory: "Memory", "Память";
    time_of_day: "Time of day", "Часы";
    needs_driver: "needs the PawnIO driver", "нужен драйвер PawnIO";
    needs_admin: "needs administrator rights", "нужны права администратора";
    needs_root: "only root can read it", "доступно только root";
    not_reported: "this computer doesn't report it", "этот компьютер его не сообщает";
    position: "Position", "Место";
    left: "Left", "Слева";
    center: "Center", "По центру";
    right: "Right", "Справа";
    center_note: "In the center the card becomes one line.", "По центру карточка становится строкой.";
    too_wide: "The line is {} px wide, the screen is {} px. Untick some readings or make the font smaller.",
        "Строка шириной {} px, а экран {} px. Убери часть показаний или уменьши шрифт.";
    size_and_background: "Size and background", "Размер и фон";
    font_size: "Font size", "Размер шрифта";
    opacity: "Background opacity", "Плотность фона";
    refresh: "Update readings every", "Обновлять показания каждые";
    refresh_note: "More often costs a little more CPU", "Чем чаще, тем чуть больше нагрузка";
    every_1: "1 s", "1 с";
    every_05: "0.5 s", "0,5 с";
    every_025: "0.25 s", "0,25 с";
    every_01: "0.1 s", "0,1 с";

    // the games page
    where_title: "Show the overlay", "Где показывать оверлей";
    only_games: "Only in games", "Только в играх";
    everywhere_too: "Everywhere", "Везде";
    about_games: "Games are found automatically. Wrong? Switch it here.", "Игры определяются сами. Ошибка? Поправь здесь.";
    how_it_works: "How it works", "Как это работает";
    about_windows: "Every open game has its own overlay, which stays inside the game's window and counts its FPS. A game is known by its folder (Steam, Epic, GOG and others), by the list of games that Windows keeps, or by how it behaves: full screen with a steady stream of frames. To change a program that is not listed, start it and it will appear here.",
        "У каждой открытой игры свой оверлей: он держится внутри её окна и считает её FPS. Игра определяется по папке (Steam, Epic, GOG и другие), по списку игр самой Windows или по поведению: полный экран и ровный поток кадров. Чтобы поправить программу, которой нет в списке, запусти её, и она появится здесь.";
    about_steamos: "The overlay follows the active game, stays inside its window and counts its FPS. A game is known by its folder, by Steam, or by how it behaves: full screen with a steady stream of frames. To change a program that is not listed, start it and it will appear here.",
        "Оверлей следует за активной игрой, держится внутри её окна и считает её FPS. Игра определяется по папке, по Steam или по поведению: полный экран и ровный поток кадров. Чтобы поправить программу, которой нет в списке, запусти её, и она появится здесь.";
    other_programs: "Other open programs", "Другие открытые программы";
    not_running: "Not running", "Не запущены";
    auto: "Auto", "Авто";
    auto_behaviour: "Auto · full screen", "Авто · полный экран";
    your_choice: "Your choice", "Твой выбор";
    is_a_game: "{} is a game", "{} — игра";
    no_programs: "No programs are open.", "Нет открытых программ.";

    // the general page
    hotkeys: "Hotkeys", "Горячие клавиши";
    key_toggle: "Show or hide", "Показать или скрыть";
    key_view: "Next view", "Следующий вид";
    key_place: "Next position", "Следующее место";
    key_none: "none", "нет";
    key_press: "Press a combination · Esc cancels", "Нажми сочетание · Esc отменяет";
    key_change: "Click to change", "Нажми, чтобы изменить";
    remove: "Remove", "Убрать";
    key_unusable: "This key can't be used, try another one", "Эту клавишу использовать нельзя, попробуй другую";
    key_typing: "{} is needed for typing. Add Ctrl or Alt", "{} нужна для набора текста. Добавь Ctrl или Alt";
    key_used: "{} is already used for “{}”", "{} уже занята: «{}»";
    key_taken: "{} is taken by another program, try another one", "{} занята другой программой, попробуй другую";
    program: "Program", "Программа";
    start_windows: "Start with Windows", "Запускать вместе с Windows";
    start_steamos: "Start with SteamOS", "Запускать вместе со SteamOS";
    start_note: "Runs in the background and waits for a game", "Работает в фоне и ждёт игру";
    language: "Language", "Язык";
    updates: "Updates", "Обновления";
    auto_update: "Automatic updates", "Автоматические обновления";
    auto_update_note: "Checked once a day, installed while no game is open", "Проверка раз в день, установка, пока не открыта игра";
    version: "Version {}", "Версия {}";
    checking: "Version {}. Checking…", "Версия {}. Проверяю…";
    newest: "Version {} is the newest one", "Версия {} — самая новая";
    check: "Check for updates", "Проверить обновления";
    update_to: "Update to {}", "Обновить до {}";
    updating: "Updating… Minitoring will be back in a moment", "Обновляю… Minitoring скоро вернётся";
    update_stuck: "The update did not finish. Try again, or download it from GitHub",
        "Обновление не завершилось. Попробуй ещё раз или скачай его с GitHub";
    up_to_date: "up to date", "обновлений нет";
    is_out: "{} is out", "вышла {}";
    whats_new: "What's new", "Что нового";
    report: "Report a problem", "Сообщить о проблеме";
    open_log: "Open log folder", "Открыть папку с журналом";
    open_folder: "Open settings folder", "Открыть папку настроек";

    // the first start
    ready: "Minitoring is ready", "Minitoring готов";
    ready_note: "The overlay appears when you open a game. This is how it will look:",
        "Оверлей появится, когда ты откроешь игру. Вот как он будет выглядеть:";
    hotkey: "Hotkey", "Горячая клавиша";
    done: "Done", "Готово";
    all_settings: "All settings", "Все настройки";
    later_note: "To change this later, click the icon next to the clock.", "Изменить это позже можно по значку рядом с часами.";

    // the icon next to the clock and its messages
    settings_menu: "Settings…", "Настройки…";
    quit: "Quit", "Выход";
    tip_hide: "{}: hide", "{}: скрыть";
    tip_show: "{}: show", "{}: показать";
    tip_in_games: "The overlay appears in games", "Оверлей появляется в играх";
    tip_hidden: "The overlay is hidden", "Оверлей скрыт";
    tip_shown: "The overlay is shown", "Оверлей показан";
    key_taken_title: "Hotkey is taken", "Клавиша занята";
    key_taken_text: "{} is used by another program. Pick a different key in the settings.",
        "{} занята другой программой. Выбери другую клавишу в настройках.";
    updated_title: "Minitoring was updated", "Minitoring обновился";
    updated_text: "This is version {}. What's new: github.com/Perchusha/minitoring/releases",
        "Это версия {}. Что нового: github.com/Perchusha/minitoring/releases";
    update_failed_title: "The update didn't work", "Обновление не удалось";
    update_failed_text: "Version {} could not be installed. You can try again in the settings.",
        "Версию {} не удалось установить. Попробовать ещё раз можно в настройках.";
}

impl Words {
    /// For a language code such as "ru" or "en_US.UTF-8"; English for everything there are no words for.
    pub fn of(code: &str) -> &'static Words {
        if code.to_ascii_lowercase().starts_with("ru") {
            &RU
        } else {
            &EN
        }
    }
    pub fn view(&self, v: View) -> &'static str {
        [self.minimal, self.detailed, self.graph][v as usize]
    }
    pub fn place(&self, p: Place) -> &'static str {
        [self.left, self.center, self.right][p as usize]
    }
    /// One of `Config::REFRESH`, in ms.
    pub fn every(&self, ms: u32) -> &'static str {
        match ms {
            500 => self.every_05,
            250 => self.every_025,
            100 => self.every_01,
            _ => self.every_1,
        }
    }
    /// The languages call themselves by their own names, whatever the window is in.
    pub fn language_name(&self, l: Language) -> &'static str {
        match l {
            Language::Auto => self.auto,
            Language::En => "English",
            Language::Ru => "Русский",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_languages_say_the_same() {
        for (name, en, ru) in ALL {
            assert!(!en.is_empty() && !ru.is_empty(), "{name} is empty");
            assert_eq!(en.matches("{}").count(), ru.matches("{}").count(), "{name} takes other things in Russian");
        }
        assert!(ALL.iter().filter(|w| w.1 != w.2).count() > ALL.len() - 5, "Russian is really there");
    }
    #[test]
    fn language_of_the_system() {
        assert_eq!(Language::Auto.words("ru_RU.UTF-8").code, "ru");
        assert_eq!(Language::Auto.words("RU").code, "ru");
        assert_eq!(Language::Auto.words("en_US.UTF-8").code, "en");
        assert_eq!(Language::Auto.words("").code, "en");
        assert_eq!(Language::En.words("ru").code, "en", "the person's own choice wins");
        assert_eq!(Language::Ru.words("en").code, "ru");
    }
    #[test]
    fn filling_in() {
        assert_eq!(
            fill(EN.too_wide, &[&1540, &1280]),
            "The line is 1540 px wide, the screen is 1280 px. Untick some readings or make the font smaller."
        );
        assert_eq!(fill(RU.key_used, &[&"F6", &RU.key_view]), "F6 уже занята: «Следующий вид»");
        assert_eq!(fill("{} and {}", &[&1]), "1 and ", "too few is no reason to stop");
        assert_eq!(fill("plain", &[&1]), "plain");
    }
}
