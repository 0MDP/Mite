//! Interface texts. A missing translation is a compile error, not a blank label.

use windows::Win32::Globalization::GetUserDefaultUILanguage;

/// Declares the struct and one constant per language from a single table, so a
/// text and its translations sit next to each other.
macro_rules! strings {
    ($($name:ident: $en:literal, $ru:literal;)*) => {
        pub struct Strings {
            $(pub $name: &'static str,)*
            pub decimal: char,
        }
        static EN: Strings = Strings { $($name: $en,)* decimal: '.' };
        static RU: Strings = Strings { $($name: $ru,)* decimal: ',' };
    };
}

strings! {
    edit: "Edit", "Изменить";
    rotate: "Rotate", "Повернуть";
    delete: "Delete", "Удалить";
    print: "Print", "Печать";
    share: "Share", "Поделиться";
    more: "More", "Ещё";
    open_with: "Open with", "Открыть с помощью";
    open_file: "Open file", "Открыть файл";
    filmstrip: "Filmstrip", "Лента кадров";
    slideshow: "Slideshow", "Слайд-шоу";
    stop_slideshow: "Stop slideshow", "Остановить слайд-шоу";
    info: "File info", "Сведения о файле";
    ocr: "Scan text", "Распознать текст";
    fit: "Zoom to fit", "По размеру окна";
    actual_size: "Actual size", "Реальный размер";
    zoom: "Zoom", "Масштаб";
    zoom_in: "Zoom in", "Увеличить";
    zoom_out: "Zoom out", "Уменьшить";
    fullscreen: "Full screen", "Во весь экран";
    exit_fullscreen: "Exit full screen", "Выйти из полноэкранного режима";
    previous: "Previous", "Предыдущее";
    next: "Next", "Следующее";
    close: "Close", "Закрыть";
    copy: "Copy", "Копировать";
    copy_path: "Copy as path", "Копировать как путь";
    open: "Open", "Открыть";
    reveal: "Show in File Explorer", "Показать в проводнике";
    wallpaper: "Set as background", "Сделать фоном рабочего стола";
    properties: "Properties", "Свойства";
    choose_app: "Choose another app…", "Выбрать другое приложение…";
    drop_hint: "Drop a picture here or open one", "Перетащите изображение сюда или откройте файл";
    pictures: "Pictures", "Изображения";
    copied: "Copied", "Скопировано";
    path_copied: "Path copied", "Путь скопирован";
    text_copied: "Text copied", "Текст скопирован";
    recycled: "Moved to the Recycle Bin", "Перемещено в корзину";
    wallpaper_set: "Desktop background changed", "Фон рабочего стола изменён";
    failed: "That didn’t work", "Не получилось";
    cannot_open: "Can’t open this picture", "Не удалось открыть изображение";
    codec_hint: "This format may need a codec from the Microsoft Store", "Возможно, для этого формата нужен кодек из Microsoft Store";
    reading_text: "Looking for text…", "Ищу текст…";
    no_text: "No text found", "Текст не найден";
    text_title: "Text", "Текст";
    text_hint: "Click a line to copy it", "Нажмите на строку, чтобы скопировать";
    file: "File", "Файл";
    taken: "Date taken", "Дата съёмки";
    modified: "Date modified", "Дата изменения";
    dimensions: "Dimensions", "Размеры";
    megapixels: "MP", "Мп";
    camera: "Camera", "Камера";
    exposure: "Exposure", "Экспозиция";
    seconds: "s", "с";
    millimetres: "mm", "мм";
    folder: "Folder", "Папка";
    of: "of", "из";
    gallery: "Gallery", "Галерея";
    all_photos: "All photos", "Все фото";
    up: "Up one folder", "На папку выше";
    path_tip: "Type or paste a path", "Ввести или вставить путь";
    path_hint: "Paste the path of a folder", "Вставьте путь к папке";
    no_such_folder: "There is no such folder", "Такой папки нет";
    downloads: "Downloads", "Загрузки";
    desktop: "Desktop", "Рабочий стол";
    subfolders: "Subfolders", "Подпапки";
    subfolders_one: "1 level down", "1 уровень ниже";
    subfolders_all: "All subfolders", "Все подпапки";
    subfolders_tip: "Add what is in the folders one level down", "Добавить фото из папок на уровень ниже";
    subfolders_one_tip: "Add what is in all folders further down", "Добавить фото из всех вложенных папок";
    subfolders_all_tip: "Show only this folder", "Показать только эту папку";
    search: "Search", "Поиск";
    clear_search: "Clear", "Очистить";
    found: "Found", "Найдено";
    nothing_found: "Nothing found", "Ничего не найдено";
    sort: "Sort", "Сортировка";
    group: "Group", "Группировка";
    view: "View", "Вид";
    formats: "File formats", "Форматы файлов";
    by_modified: "Date modified", "По дате изменения";
    by_created: "Date created", "По дате создания";
    by_name: "Name", "По имени";
    by_size: "Size", "По размеру";
    ascending: "Ascending", "По возрастанию";
    descending: "Descending", "По убыванию";
    group_none: "No groups", "Без группировки";
    group_day: "By day", "По дням";
    group_month: "By month", "По месяцам";
    group_year: "By year", "По годам";
    group_format: "By format", "По формату";
    river: "River", "Река";
    squares: "Squares", "Квадраты";
    larger: "Larger", "Крупнее";
    smaller: "Smaller", "Мельче";
    all_pictures: "Photos and GIFs", "Фото и GIF";
    all_videos: "Videos", "Видео";
    count_photos: "Photos", "Фотографий";
    count_videos: "videos", "видео";
    count_hidden: "hidden", "скрыто";
    play: "Play", "Воспроизвести";
    pause: "Pause", "Пауза";
    mute: "Mute", "Выключить звук";
    unmute: "Unmute", "Включить звук";
    cannot_play: "Windows can’t play this video", "Windows не может воспроизвести это видео";
    length: "Length", "Длительность";
    searching: "Looking for pictures…", "Ищу изображения…";
    no_pictures: "No pictures here", "Здесь нет изображений";
    no_date: "No date", "Без даты";
    settings: "Settings", "Настройки";
    backdrop: "Window background", "Фон окна";
    wheel_leafs: "Leaf with the wheel", "Листать колесом";
    wheel_zooms_note: "Now it zooms; Ctrl + wheel leafs", "Сейчас приближает, с Ctrl — листает";
    wheel_leafs_note: "Ctrl + wheel zooms", "С Ctrl — приближает";
    shades: "Glow behind pictures", "Свечение под фото";
    shades_note: "Shadow or light around them", "Тень или свет вокруг снимка";
    rounded: "Rounded corners", "Скруглённые углы";
    rounded_note: "Of the picture, very slightly", "Совсем немного, у самого снимка";
    bars: "Buttons around a picture", "Кнопки при просмотре";
    islands: "Islands", "Острова";
    islands_note: "In groups, above and below", "Группами сверху и снизу";
    floating: "Floating bar", "Плавающая панель";
    floating_note: "One bar on the picture", "Одна полоска поверх снимка";
    hide_bar: "Hide the bar", "Скрыть панель";
    show_bar: "Show the bar", "Показать панель";
    icons_by: "Icons by Icons8", "Иконки: Icons8";
    plain: "Plain", "Обычный";
    plain_note: "One even colour", "Ровный цвет без эффектов";
    mica: "Mica", "Mica";
    mica_note: "Tinted by your wallpaper", "Оттенок от обоев";
    mica_alt: "Mica Alt", "Mica Alt";
    mica_alt_note: "Deeper and darker", "Глубже и темнее";
}

pub fn strings() -> &'static Strings {
    const PRIMARY_LANGUAGE: u16 = 0x3ff;
    const RUSSIAN: u16 = 0x19;
    // SAFETY: no arguments, no preconditions.
    match unsafe { GetUserDefaultUILanguage() } & PRIMARY_LANGUAGE {
        RUSSIAN => &RU,
        _ => &EN,
    }
}

impl Strings {
    /// Formats with at most `digits` decimals and no trailing zeros.
    pub fn number(&self, v: f64, digits: usize) -> String {
        let s = format!("{v:.digits$}");
        let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
        s.replace('.', &self.decimal.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(EN.number(2.80, 1), "2.8");
        assert_eq!(RU.number(24.2, 1), "24,2");
        assert_eq!(EN.number(50.0, 1), "50");
        assert_eq!(EN.number(100.0, 0), "100");
    }
}
