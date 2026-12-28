//! Interface texts. A missing translation is a compile error, not a blank label.

use windows::Win32::Globalization::GetUserDefaultUILanguage;

use crate::settings::Language;

/// Declares the struct and one constant per language from a single table, so a
/// text and its translations sit next to each other.
macro_rules! strings {
    ($($name:ident: $en:literal, $ru:literal;)*) => {
        pub struct Strings {
            $(pub $name: &'static str,)*
            pub decimal: char,
            /// Which of the forms of a word goes with a number.
            form: fn(usize) -> usize,
            pub north_south: [&'static str; 2],
            pub east_west: [&'static str; 2],
        }
        static EN: Strings = Strings { $($name: $en,)* decimal: '.', form: |n| usize::from(n != 1), north_south: ["N", "S"], east_west: ["E", "W"] };
        static RU: Strings = Strings { $($name: $ru,)* decimal: ',', form: russian, north_south: ["с. ш.", "ю. ш."], east_west: ["в. д.", "з. д."] };
    };
}

/// "1 файл, 2 файла, 5 файлов", but "11 файлов".
fn russian(n: usize) -> usize {
    match (n % 10, n % 100) {
        (_, 11..=14) => 2,
        (1, _) => 0,
        (2..=4, _) => 1,
        _ => 2,
    }
}

strings! {
    original: "Original", "Оригинал";
    cannot_edit: "This file can’t be edited", "Этот файл нельзя изменить";
    room_crop: "Crop", "Кадр";
    room_light: "Light", "Свет";
    room_color: "Colour", "Цвет";
    room_look: "Look", "Образ";
    room_draw: "Draw", "Рисунок";
    room_erase: "Erase", "Стереть";
    room_behind: "Background", "Фон";
    room_hide: "Hide", "Скрыть";
    angle: "Angle", "Наклон";
    rotate_short: "Turn", "Поворот";
    flip: "Mirror", "Отразить";
    reset: "Reset", "Сбросить";
    aspect_free: "Free", "Свободно";
    aspect_original: "Original", "Исходный";
    auto_light: "Auto", "Авто";
    light_exposure: "Exposure", "Экспозиция";
    brightness: "Brightness", "Яркость";
    contrast: "Contrast", "Контраст";
    sharpness: "Sharpness", "Резкость";
    vignette: "Vignette", "Виньетка";
    saturation: "Saturation", "Насыщ.";
    warmth: "Warmth", "Теплота";
    tint: "Tint", "Оттенок";
    borrow_step: "Colours from", "Цвета с фото";
    borrow_short: "From photo", "С фото";
    borrow_other: "Choose another", "Выбрать другое";
    borrow_stop: "Don’t use its colours", "Убрать эти цвета";
    look_plain: "None", "Без образа";
    look_film: "Film", "Плёнка";
    look_warm: "Evening", "Вечер";
    look_cold: "Frost", "Мороз";
    look_faded: "Faded", "Выцвет";
    look_sepia: "Sepia", "Сепия";
    look_mono: "Mono", "Ч/б";
    look_noir: "Noir", "Нуар";
    eraser_short: "Eraser", "Ластик";
    network: "Better quality", "Точнее";
    erased: "Erased", "Стёрто";
    behind_keep: "Keep", "Оставить";
    behind_blur: "Blur", "Размыть";
    behind_remove: "Remove", "Убрать";
    behind_fill: "Colour", "Цвет";
    cover_blocks: "Pixels", "Пиксели";
    cover_blur: "Blur", "Размытие";
    cover_black: "Black", "Чёрный";
    find_faces: "Faces", "Лица";
    find_texts: "Text", "Текст";
    cover_with: "Cover with", "Чем закрывать";
    find_and_hide: "Find and hide", "Найти и скрыть";
    fill_with: "Fill with", "Залить цветом";
    look_strength: "Strength", "Сила образа";
    note_look: "Choose a look to set its strength", "Выберите образ, чтобы настроить его силу";
    note_borrow: "Choose a photo: this one will take on its colours", "Выберите фото, и это станет похожим на него по цвету";
    note_behind: "How blurred the background is can be set after choosing “Blur”", "Силу размытия можно настроить, если выбрать «Размыть»";
    note_black: "Black hides everything, there is nothing to set", "Чёрный закрывает полностью, настраивать нечего";
    none_found: "Nothing found", "Ничего не найдено";
    shown_again: "Shown again", "Снова видно";
    history: "Steps", "История";
    was_before: "Before", "Было";
    is_after: "After", "Стало";
    compare: "Before and after. Hold Space to see the original", "Было и стало. Удерживайте пробел, чтобы увидеть оригинал";
    edits: "Edits", "Правки";
    edit_panel: "Histogram and steps", "Гистограмма и история";
    leave_editor: "Back to the photo", "Вернуться к фото";
    undo: "Undo", "Отменить действие";
    redo: "Redo", "Вернуть действие";
    hint_erase: "Paint over what should go", "Закрасьте то, что нужно убрать";
    hint_hide: "Drag a frame over what should be hidden. Click a frame to remove it", "Обведите рамкой то, что нужно скрыть. Клик по рамке её убирает";
    offer_eraser: "Erase objects and people", "Стереть предметы и людей";
    offer_eraser_note: "This needs a model. It is downloaded once and works on this computer: your photos are not sent anywhere.", "Для этого нужна модель. Она скачивается один раз и работает на этом компьютере: фото никуда не отправляются.";
    offer_cutter: "Change the background", "Изменить фон";
    offer_cutter_note: "To find the background, a model is needed. It is downloaded once and works on this computer: your photos are not sent anywhere.", "Чтобы найти фон, нужна модель. Она скачивается один раз и работает на этом компьютере: фото никуда не отправляются.";
    get: "Download", "Скачать";
    getting: "Downloading…", "Скачивается…";
    without_network: "Small spots without it", "Без неё, для мелких пятен";
    getting_eraser: "Downloading the model for erasing", "Скачивается модель для стирания";
    getting_cutter: "Downloading the model for backgrounds", "Скачивается модель для фона";
    looking_for_server: "Choosing the fastest server…", "Выбираю самый быстрый сервер…";
    checking_file: "Checking the file…", "Проверяю файл…";
    fetched: "The model is ready", "Модель готова";
    fetched_note: "You can use it in the editor now", "Ей уже можно пользоваться в редакторе";
    not_fetched: "The model could not be downloaded", "Не удалось скачать модель";
    not_fetched_note: "Try again: it goes on where it stopped", "Попробуйте ещё раз, загрузка продолжится";
    mb: "MB", "МБ";
    mb_per_second: "MB/s", "МБ/с";
    copy_edits: "Copy the edits for other photos", "Скопировать правки для других фото";
    edits_copied: "Copied. Right-click photos in the gallery to apply", "Скопировано. Примените к другим фото правой кнопкой в галерее";
    nothing_to_copy: "Only light, colour and look can be copied", "Копируются только свет, цвет и образ";
    apply_edits: "Apply the edits", "Применить правки";
    apply_question: "Apply the edits to", "Применить правки:";
    apply_note: "You can return to the originals later", "Оригиналы потом можно вернуть";
    apply: "Apply", "Применить";
    applying: "Applying the edits", "Применяю правки";
    applied: "The edits are applied", "Правки применены";
    not_applied: "failed", "не получилось";
    revert: "Return to the original", "Вернуть оригинал";
    reverted: "The original is back", "Оригинал возвращён";
    edits_note: "Your edits will be lost. Esc takes you back to them", "Правки пропадут. Esc вернёт к редактированию";
    edits_lost: "Your edits will be lost", "Правки пропадут";
    quick_draw: "Quick drawing button", "Кнопка быстрого рисования";
    quick_draw_note: "In the corner of the photo", "В углу фото при просмотре";
    stored: "Disk space", "Место на диске";
    models: "Models on this computer", "Модели на этом компьютере";
    model_text: "Better text recognition", "Улучшенное распознавание";
    model_formulas: "Formulas", "Формулы";
    model_eraser: "Erasing objects", "Стирание объектов";
    model_cutter: "Background", "Замена фона";
    model_here: "Downloaded", "Скачано";
    model_missing: "Not downloaded", "Не скачано";
    delete_model: "Delete the model", "Удалить модель";
    without_text: "Text will be read by Windows alone. It can be downloaded again", "Текст будет читать только Windows. Можно скачать снова";
    without_formulas: "Formulas will be read as plain text. It can be downloaded again", "Формулы станут обычным текстом. Можно скачать снова";
    without_eraser: "Erasing will only blur over. It can be downloaded again", "Стирание станет проще и грубее. Можно скачать снова";
    without_cutter: "The background can’t be changed then. It can be downloaded again", "Менять фон не получится. Можно скачать снова";
    getting_text: "Downloading text recognition", "Скачивается распознавание текста";
    getting_formulas: "Downloading formulas", "Скачиваются формулы";
    ask_networks: "Read text better?", "Улучшить распознавание?";
    ask_networks_note: "More languages, turned text, exact signs. Works offline", "Больше языков, текст под углом, точные знаки. Без интернета";
    as_it_is: "Keep as it is", "Оставить как есть";
    copy_markdown: "Copy as Markdown", "Копировать как Markdown";
    code_text: "Text in the code. Click to copy", "Текст в коде. Нажмите, чтобы копировать";
    even: "Same loudness", "Одинаковая громкость";
    even_note: "Loud ones are lower, quiet ones louder", "Громкие тише, тихие громче";
    site_icons: "Icons of sites in QR codes", "Значки сайтов у QR-кодов";
    site_icons_note: "The site sees your IP before you click", "Сайт увидит ваш IP ещё до нажатия";
    stored_originals: "Originals of edited photos", "Оригиналы изменённых фото";
    delete_stored: "Delete from the disk", "Удалить с диска";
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
    wallpaper: "Set as background", "Установить как фон";
    save_as: "Save in another format", "Сохранить в другом формате";
    resize: "Resize", "Изменить размер";
    format: "Format", "Формат";
    quality: "Quality", "Качество";
    lossless: "Nothing is lost in this format", "Сохраняется без потерь";
    size_title: "Size in pixels", "Размер в пикселях";
    keep_exif: "Camera data", "Данные о съёмке";
    keep_exif_note: "Date, camera and place", "Дата, камера и место";
    no_exif_note: "Not kept in this format", "В этом формате не сохраняются";
    before: "Now", "Сейчас";
    after: "Afterwards", "Станет";
    counting: "Working it out…", "Считаю…";
    save: "Save", "Сохранить";
    save_copy: "Save a copy", "Сохранить копию";
    more_ways: "Other ways to save", "Другие варианты";
    cancel: "Cancel", "Отмена";
    original_goes: "The original goes to the Recycle Bin", "Исходный файл попадёт в корзину";
    original_stays: "The original stays", "Исходный файл останется";
    saved: "Saved", "Сохранено";
    properties: "Properties", "Свойства";
    visual_search: "Visual search", "Визуальный поиск";
    google: "Google", "Google";
    yandex: "Yandex", "Яндекс";
    bing: "Bing", "Bing";
    opening_browser: "Opening the browser…", "Открываю в браузере…";
    cast: "Show on a TV", "Показать на телевизоре";
    looking_for_devices: "Looking for devices…", "Ищу устройства…";
    no_devices: "None found. Look again", "Не найдено. Искать ещё раз";
    wireless_display: "Wireless display (Miracast)", "Беспроводной дисплей (Miracast)";
    stop_casting: "Stop showing", "Остановить трансляцию";
    connecting: "Connecting", "Подключаюсь";
    casting_to: "Now on", "Показываю на";
    casting_stopped: "No longer shown on the TV", "Трансляция остановлена";
    cannot_cast: "The TV can’t show this file", "Телевизор не смог показать этот файл";
    no_connection: "Can’t reach the TV", "Не удалось подключиться к телевизору";
    report: "Report a problem", "Сообщить об ошибке";
    film_height: "Height of the filmstrip", "Высота ленты";
    choose_app: "Choose another app…", "Выбрать другое приложение…";
    drop_hint: "Drop a picture here or open one", "Перетащите изображение сюда или откройте файл";
    pictures: "Pictures", "Изображения";
    copied: "Copied", "Скопировано";
    path_copied: "Path copied", "Путь скопирован";
    text_copied: "Text copied", "Текст скопирован";
    delete_all: "Delete", "Удалить";
    delete_note: "They go to the Recycle Bin. Ctrl+Z brings them back", "Они попадут в корзину, Ctrl+Z их вернёт";
    not_again: "Don’t ask again", "Больше не спрашивать";
    deleting: "Deleting", "Удаление";
    ask_delete: "Ask before deleting", "Спрашивать перед удалением";
    ask_delete_note: "If several files are selected", "Если выбрано несколько файлов";
    restored: "Restored", "Возвращено";
    cannot_restore: "It is no longer in the Recycle Bin", "В корзине этого уже нет";
    nothing_deleted: "Nothing to restore", "Возвращать нечего";
    recycled: "Moved to the Recycle Bin", "Перемещено в корзину";
    wallpaper_set: "Desktop background changed", "Фон рабочего стола изменён";
    draw: "Draw", "Рисовать";
    stop_drawing: "Put the tools away", "Убрать инструменты";
    brush: "Brush", "Кисть";
    marker: "Marker", "Маркер";
    laser: "Laser pointer: fades and is not saved", "Лазер: след исчезает и не сохраняется";
    eraser: "Eraser: only for what you have drawn", "Ластик: стирает только нарисованное";
    thickness: "Thickness", "Толщина";
    color: "Colour", "Цвет";
    saving: "Saving…", "Сохраняю…";
    unsaved_drawing: "Close without saving?", "Закрыть без сохранения?";
    unsaved_note: "What you have drawn will be lost", "То, что вы нарисовали, пропадёт";
    discard_drawing: "Discard the changes?", "Отменить изменения?";
    discard_note: "What you have drawn will be lost. Esc takes you back to it", "Нарисованное пропадёт. Esc вернёт к рисунку";
    discard: "Discard", "Отменить";
    go_back: "Go back", "Вернуться";
    chart_colors: "Colours", "Цвета";
    chart_colors_note: "How bright red, green and blue are", "Яркость красного, зелёного и синего";
    shadows: "Shadows", "Тени";
    midtones: "Midtones", "Средние тона";
    highlights: "Highlights", "Света";
    chart_sound: "Sound", "Звук";
    chart_sound_note: "Loudness in dB by frequency in Hz", "Громкость в дБ по частотам в Гц";
    thousand: "k", "к";
    repeat_off: "Repeat: off", "Повтор: выключен";
    repeat_one: "Repeat: this video", "Повтор: это видео";
    repeat_all: "Repeat: all videos of the folder", "Повтор: все видео папки";
    rescue: "Try to repair", "Попробовать восстановить";
    rescuing: "Repairing…", "Восстанавливаю…";
    rescued: "Recovered", "Восстановлено";
    cannot_rescue: "There is nothing left to recover", "Восстановить не получилось";
    only_sound: "This file only has sound", "В этом файле только звук";
    failed: "That didn’t work", "Не получилось";
    cannot_open: "Can’t open this picture", "Не удалось открыть изображение";
    codec_hint: "This format may need a codec from the Microsoft Store", "Возможно, для этого формата нужен кодек из Microsoft Store";
    reading_text: "Looking for text…", "Ищу текст…";
    no_text: "No text found", "Текст не найден";
    pick_first: "Select text or click a paragraph", "Выделите текст или нажмите на абзац";
    reading_formulas: "Reading formulas…", "Читаю формулы…";
    text_title: "Text", "Текст";
    text_hint: "Click a paragraph to copy it, or select on the photo", "Нажмите на абзац или выделите текст на фото";
    taken: "Date taken", "Дата съёмки";
    modified: "Date modified", "Дата изменения";
    dimensions: "Dimensions", "Размеры";
    megapixels: "MP", "Мп";
    camera: "Camera", "Камера";
    aperture: "Aperture", "Диафрагма";
    exposure: "Exposure", "Выдержка";
    focal: "Focal length", "Фокус";
    in_35mm: "on 35 mm film", "в 35-мм экв.";
    with_flash: "With flash", "Со вспышкой";
    no_flash: "No flash", "Без вспышки";
    place: "Place", "Место съёмки";
    show_on_map: "Show on a map", "Показать на карте";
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
    chosen: "selected", "выбрано";
    files: "file|files", "файл|файла|файлов";
    folders: "folder|folders", "папка|папки|папок";
    and: "and", "и";
    suggested: "Suggested", "Рекомендуем";
    other_folders: "Other folders", "Остальные папки";
    documents: "Documents", "Документы";
    music: "Music", "Музыка";
    hide_folder: "Hide from the gallery", "Скрыть из галереи";
    folder_hidden: "Hidden from the gallery", "Папка скрыта из галереи";
    hidden_folders: "Folders hidden from the gallery", "Папки, скрытые из галереи";
    add_folder: "Add a folder…", "Добавить папку…";
    show_again: "Show it again", "Показывать снова";
    viewing: "Viewing", "Просмотр";
    video: "Video", "Видео";
    autoplay: "Play at once", "Автовоспроизведение";
    autoplay_note: "As soon as a video is opened", "Сразу при открытии видео";
    default_volume: "Default volume", "Громкость по умолчанию";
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
    interface: "Interface", "Интерфейс";
    language: "Language", "Язык";
    automatic: "System", "Системный";
    ui_scale: "Size of everything, %", "Масштаб интерфейса, %";
    text_scale: "Size of texts, %", "Размер текста, %";
    byte_units: "bytes|KB|MB|GB|TB", "байт|КБ|МБ|ГБ|ТБ";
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

pub fn strings(language: Language) -> &'static Strings {
    const PRIMARY_LANGUAGE: u16 = 0x3ff;
    const RUSSIAN: u16 = 0x19;
    // SAFETY: no arguments, no preconditions.
    let system = || unsafe { GetUserDefaultUILanguage() } & PRIMARY_LANGUAGE;
    match language {
        Language::English => &EN,
        Language::Russian => &RU,
        Language::Auto if system() == RUSSIAN => &RU,
        Language::Auto => &EN,
    }
}

impl Strings {
    /// "3 files", from one of the texts with several forms.
    pub fn count(&self, n: usize, forms: &str) -> String {
        format!("{n} {}", forms.split('|').nth((self.form)(n)).unwrap_or_default())
    }

    /// "5.28 MB": three digits, the rest cut off as Windows does it.
    pub fn size(&self, bytes: u64) -> String {
        let mut units = self.byte_units.split('|');
        let mut unit = units.next().unwrap_or_default();
        let mut v = bytes as f64;
        while v >= 1000.0
            && let Some(next) = units.next()
        {
            (v, unit) = (v / 1024.0, next);
        }
        let digits = match v {
            _ if bytes < 1000 => 0,
            v if v < 10.0 => 2,
            v if v < 100.0 => 1,
            _ => 0,
        };
        let k = 10f64.powi(digits);
        let v = format!("{:.*}", digits as usize, (v * k).floor() / k);
        format!("{} {unit}", v.replace('.', &self.decimal.to_string()))
    }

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
    fn counts() {
        let files = [1, 2, 5, 11, 21, 112].map(|n| RU.count(n, RU.files));
        let expected = ["1 файл", "2 файла", "5 файлов", "11 файлов", "21 файл", "112 файлов"];
        assert_eq!(files, expected);
        assert_eq!(
            [0, 1, 21].map(|n| EN.count(n, EN.folders)),
            ["0 folders", "1 folder", "21 folders"]
        );
    }

    #[test]
    fn sizes() {
        let en = [0, 999, 1000, 1024, 5_540_000, 104_857_600, 1 << 40].map(|n| EN.size(n));
        let expected =
            ["0 bytes", "999 bytes", "0.97 KB", "1.00 KB", "5.28 MB", "100 MB", "1.00 TB"];
        assert_eq!(en, expected);
        assert_eq!(RU.size(51_405), "50,2 КБ");
    }

    #[test]
    fn numbers() {
        assert_eq!(EN.number(2.80, 1), "2.8");
        assert_eq!(RU.number(24.2, 1), "24,2");
        assert_eq!(EN.number(50.0, 1), "50");
        assert_eq!(EN.number(100.0, 0), "100");
    }
}
