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
    hello: "Welcome to", "Добро пожаловать в";
    hello_note: "A few steps: text, look and icons. The result is visible at once, and everything can be changed later in the settings.", "Несколько шагов: текст, вид и иконки. Результат видно сразу, а поменять всё можно и потом, в настройках.";
    set_up: "Set it up my way", "Настроить под себя";
    just_usual: "Just the usual, please, I need nothing special", "Я хочу всё как обычно, мне ничего не надо";
    page_text: "Language and text", "Язык и текст";
    page_text_note: "Every choice shows right away, in this window too.", "Любой выбор сразу виден, и в этом окне тоже.";
    page_theme: "Theme and background", "Тема и фон";
    page_theme_note: "Light, dark or like Windows, with a plain or a tinted background.", "Светлая, тёмная или как в Windows, а фон ровный или с оттенком обоев.";
    page_bars: "Buttons and photos", "Кнопки и фото";
    page_bars_note: "Where the buttons are, and how a photo looks when it is open.", "Где лежат кнопки и как выглядит открытое фото.";
    page_ahead: "Download in advance", "Скачать заранее";
    page_ahead_note: "These work offline, on this computer. Nothing has to be chosen: Mite asks when one is needed.", "Работают без интернета, на этом компьютере. Можно ничего не выбирать: Mite спросит, когда понадобится.";
    page_icons: "Icons", "Иконки";
    page_icons_note: "The last question: with which icons.", "Последний вопрос: с какими иконками.";
    icons_about: "These icons were drawn by Icons8, and the rights to them belong to Icons8. They come with Mite only as a part of its interface: they must not be passed on separately or used in other projects without a licence from Icons8.", "Эти иконки нарисовали в Icons8, и права на них принадлежат Icons8. С Mite они идут только как часть его интерфейса: распространять их отдельно или брать в другие проекты без лицензии Icons8 нельзя.";
    icon_terms: "Licence terms", "Условия лицензии";
    consent: "I have read this and accept it", "Условия прочитаны и приняты";
    consent_note: "Without it, the usual Windows icons are shown", "Без галочки будут обычные иконки Windows";
    ready: "Done", "Готово";
    backward: "Back", "Назад";
    icons_section: "Icons", "Иконки";
    icons_consent: "Icons8 terms accepted", "Условия Icons8 приняты";
    icons_shown: "The icons by Icons8 are shown", "Показаны иконки Icons8";
    icons_usual: "The usual Windows icons are shown", "Показаны иконки Windows";
    icons_missing: "The file is missing, click to download", "Файла нет, нажатие скачает его";
    icons_stay: "The file with the icons could not be deleted", "Не удалось удалить файл с иконками";
    getting_icons: "Downloading the icons", "Загрузка иконок";
    ask_no_icons: "Go on without the Icons8 icons?", "Точно без иконок Icons8?";
    ask_no_icons_note: "Their file will be deleted from this computer", "Их файл удалится с этого компьютера";
    without_them: "Without them", "Без них";
    font: "Font", "Шрифт";
    letters: "Aa", "Аа";
    topic_looks: "Appearance", "Оформление";
    topic_looks_note: "Theme, window background, animations and icons.", "Тема, фон окна, анимации и иконки.";
    topic_viewing_note: "Where the buttons are, how a photo looks and how to browse.", "Где лежат кнопки, как выглядит фото и как листать.";
    topic_gallery_note: "What is shown there, and what is not.", "Что в ней показывать, а что нет.";
    topic_video_note: "How videos start and how loud they are.", "Как начинаются видео и с какой громкостью.";
    topic_files: "Files", "Файлы";
    topic_files_note: "What opens files, and what happens when they are deleted.", "Что открывает файлы и что происходит при их удалении.";
    topic_models: "AI models", "ИИ-модели";
    topic_models_note: "They work offline, on this computer. Switching one off deletes it from the disk.", "Работают без интернета, на этом компьютере. Выключенная модель удаляется с диска.";
    topic_about: "About", "О программе";
    topic_about_note: "Photos and videos on Windows, with open source code (AGPL-3.0).", "Фото и видео на Windows, с открытым исходным кодом (AGPL-3.0).";
    head_photo: "Photo", "Фото";
    head_leafing: "Browsing", "Листание";
    head_search: "Search in photos", "Поиск по фото";
    animations: "Animations", "Анимации";
    motion_system: "Like Windows", "Как в Windows";
    motion_on: "On", "Включены";
    motion_off: "Off", "Выключены";
    enlarge: "Enlarge small pictures", "Увеличивать маленькие картинки";
    enlarge_note: "Up to the size of the window", "До размера окна";
    endless: "Browse in a circle", "Листать по кругу";
    endless_note: "After the last photo comes the first one", "За последним фото снова первое";
    slide_time: "Slideshow, seconds per photo", "Слайдшоу, секунд на фото";
    updates: "New versions of Mite", "Новые версии Mite";
    updates_tell: "Tell me", "Сообщать";
    updates_install: "Install by itself", "Ставить самому";
    updates_off: "Don’t check", "Не проверять";
    check_now: "Check for updates", "Проверить обновления";
    up_to_date: "No newer version", "Новее версии нет";
    not_checked: "Couldn’t check for updates", "Не удалось проверить обновления";
    not_checked_note: "Check the internet connection and try again", "Проверьте интернет и повторите";
    new_version: "A new version is out", "Вышла новая версия";
    new_version_here: "Installed, restart to use it", "Установлена, нужен перезапуск";
    restart: "Restart", "Перезапустить";
    not_updated: "Couldn’t update Mite", "Не удалось обновить Mite";
    not_updated_note: "Try again later or download it from GitHub", "Повторите позже или скачайте с GitHub";
    reset_all: "Reset all settings", "Сбросить все настройки";
    reset_it: "Reset", "Сбросить";
    ask_reset: "Reset all settings?", "Сбросить все настройки?";
    ask_reset_note: "Hidden folders and downloaded models stay", "Скрытые папки и скачанные модели останутся";
    page_install: "Install", "Установка";
    page_install_note: "Mite goes into your own programs folder and into the Start menu. No administrator rights are needed.", "Mite встанет в папку ваших программ и появится в меню «Пуск». Права администратора не нужны.";
    page_installed: "Installed", "Готово, установлен";
    page_installed_note: "To open photos and videos with Mite, choose it in the settings of Windows: it lets only you decide that.", "Чтобы фото и видео открывались в Mite, выберите его в параметрах Windows: решать это там можете только вы.";
    page_remove: "Uninstall", "Удаление";
    page_remove_note: "Your photos and videos stay where they are. The settings include downloaded models and the originals of edited photos.", "Ваши фото и видео останутся на месте. Вместе с настройками удалятся скачанные модели и оригиналы изменённых фото.";
    page_removed: "Uninstalled", "Удалён";
    page_removed_note: "Mite is no longer among your programs.", "Mite больше нет среди ваших программ.";
    install: "Install", "Установить";
    update: "Update", "Обновить";
    launch: "Open Mite", "Открыть Mite";
    uninstall: "Uninstall", "Удалить";
    on_desktop: "Shortcut on the desktop", "Ярлык на рабочем столе";
    forget_all: "Delete the settings, too", "Удалить и настройки";
    make_default: "Open photos and videos with Mite", "Открывать фото и видео в Mite";
    install_here: "Install Mite on this computer", "Установить Mite на этот компьютер";
    not_installed: "Couldn’t install Mite", "Не удалось установить Mite";
    not_removed: "Couldn’t remove everything. Close other windows of Mite and try again", "Не всё удалилось. Закройте другие окна Mite и повторите";
    picture_file: "Picture", "Изображение";
    video_file: "Video", "Видео";
    about_program: "Views and edits photos and videos", "Просмотр и правка фото и видео";
    welcome_again: "Open the welcome window", "Открыть приветственное окно";
    sample_name: "Sunset.jpg", "Закат.jpg";
    icons_gone: "Will be downloaded again", "Скачаются заново";
    plain_short: "Even grey", "Ровный серый";
    mica_short: "From wallpaper", "Цвет от обоев";
    mica_alt_short: "Darker", "Темнее";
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
    borrow_stop: "Remove the transferred colours", "Отменить перенос цветов";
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
    cover_with: "Cover with", "Способ скрытия";
    find_and_hide: "Find and hide", "Найти и скрыть";
    fill_with: "Fill with", "Залить цветом";
    look_strength: "Intensity", "Интенсивность";
    note_look: "Choose a look to set its intensity", "Выберите образ, чтобы настроить его интенсивность";
    note_borrow: "Choose the photo to take the colours from", "Выберите фото, цвета которого нужно перенести";
    note_behind: "The intensity can be set for “Blur”", "Интенсивность размытия доступна в режиме «Размыть»";
    note_black: "There are no settings for black", "Для чёрной заливки настройки не предусмотрены";
    none_found: "Nothing found", "Ничего не найдено";
    shown_again: "No longer hidden", "Скрытие отменено";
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
    offer_eraser: "Generative object removal", "Генеративное удаление объектов";
    offer_eraser_note: "This needs a model. It is downloaded once and works on this computer: your photos are not sent anywhere.", "Для этого нужна модель. Она скачивается один раз и работает на этом компьютере: фото никуда не отправляются.";
    offer_cutter: "Automatic background removal", "Автоматическое вырезание фона";
    offer_cutter_note: "To find the background, a model is needed. It is downloaded once and works on this computer: your photos are not sent anywhere.", "Чтобы найти фон, нужна модель. Она скачивается один раз и работает на этом компьютере: фото никуда не отправляются.";
    get: "Download", "Скачать";
    getting: "Downloading…", "Загрузка…";
    without_network: "Continue without the model", "Продолжить без модели";
    getting_eraser: "Downloading object removal", "Загрузка удаления объектов";
    getting_cutter: "Downloading background removal", "Загрузка вырезания фона";
    looking_for_server: "Choosing a server…", "Выбор сервера…";
    checking_file: "Checking the file…", "Проверка файла…";
    fetched: "The model is installed", "Модель установлена";
    fetched_note: "It is ready to use", "Функция готова к работе";
    not_fetched: "The model could not be downloaded", "Не удалось скачать модель";
    not_fetched_note: "Try again to resume the download", "Повторите попытку, загрузка продолжится";
    mb: "MB", "МБ";
    mb_per_second: "MB/s", "МБ/с";
    copy_edits: "Copy the edits for other photos", "Скопировать правки для других фото";
    edits_copied: "Copied. Right-click photos in the gallery to apply", "Скопировано. Примените через меню фото в галерее";
    nothing_to_copy: "Only light, colour and look can be copied", "Копируются только свет, цвет и образ";
    apply_edits: "Apply the edits", "Применить правки";
    apply_question: "Apply the edits to", "Применить правки:";
    apply_note: "The originals can be restored later", "Оригиналы можно будет восстановить";
    apply: "Apply", "Применить";
    applying: "Applying the edits", "Применение правок";
    applied: "The edits are applied", "Правки применены";
    not_applied: "failed", "с ошибкой";
    revert: "Restore the original", "Восстановить оригинал";
    reverted: "The original is restored", "Оригинал восстановлен";
    edits_note: "Unsaved edits will be lost. Press Esc to go back", "Несохранённые правки будут потеряны. Esc — вернуться";
    edits_lost: "Unsaved edits will be lost", "Несохранённые правки будут потеряны";
    quick_draw: "Quick drawing button", "Кнопка быстрого рисования";
    quick_draw_note: "In the corner of the photo", "В углу фото при просмотре";
    stored: "Disk space", "Место на диске";
    model_text: "Better text recognition", "Улучшенное распознавание текста";
    model_formulas: "Formula recognition", "Распознавание формул";
    model_eraser: "Generative object removal", "Генеративное удаление объектов";
    model_cutter: "Automatic background removal", "Автоматическое вырезание фона";
    model_search: "AI search by photo content", "ИИ-поиск по содержимому фото";
    model_here: "Downloaded", "Скачано";
    delete_model: "Delete", "Удалить";
    without_text: "Text will be read by Windows. The model can be downloaded again", "Текст будет распознавать Windows. Модель можно скачать снова";
    without_formulas: "Formulas will be read as text. The model can be downloaded again", "Формулы станут текстом. Модель можно скачать снова";
    without_eraser: "Erasing will be less precise. The model can be downloaded again", "Удаление станет менее точным. Модель можно скачать снова";
    without_cutter: "Backgrounds can’t be removed. It can be downloaded again", "Вырезание фона отключится. Модель можно скачать снова";
    without_search: "Only names will be searched. The model can be downloaded again", "Поиск только по именам. Модель можно скачать снова";
    getting_text: "Downloading text recognition", "Загрузка распознавания текста";
    getting_formulas: "Downloading formula recognition", "Загрузка распознавания формул";
    getting_search: "Downloading AI search", "Загрузка ИИ-поиска по фото";
    ask_search: "Turn on AI search?", "Включить ИИ-поиск?";
    ask_search_note: "Works offline: photos stay on this computer", "Работает без интернета: фото не покидают компьютер";
    ask_hide: "Hide folders from the gallery?", "Скрыть папки из галереи?";
    ask_hide_note: "Hidden folders are neither shown nor scanned", "Скрытые папки не показываются и не сканируются";
    skip: "Skip", "Пропустить";
    go_on: "Next", "Далее";
    ask_scan: "Scan photos now?", "Сканировать фото сейчас?";
    ask_scan_note: "Required once for AI search. Photos stay on this computer", "Нужно один раз. Фото не покидают компьютер";
    ask_scan_later_note: "Starts after the download. Photos stay on this computer", "Начнётся после загрузки. Фото не покидают компьютер";
    scan_slow: "Slow", "Медленно";
    scan_fast: "Fast", "Быстро";
    up_to: "up to", "до";
    of_processor: "% of the processor", "% процессора";
    new_files: "New files", "Новых файлов";
    not_needed: "No, thanks", "Не нужно";
    turn_on: "Turn on", "Включить";
    turn_off: "Turn off", "Отключить";
    ask_texts: "Search for text on photos, too?", "Искать и по тексту на фото?";
    ask_texts_note: "Receipts, screenshots, documents. The first scan takes a while", "Чеки, скриншоты, документы. Первое сканирование долгое";
    ask_texts_get: "Receipts, screenshots, documents. Model: 45 MB, offline", "Чеки, скриншоты, документы. Модель 45 МБ, без интернета";
    forget_texts: "Turn off the search by text?", "Отключить поиск по тексту?";
    forget_texts_note: "The recognized text will be deleted from this computer", "Распознанный текст будет удалён с компьютера";
    find_text: "Search by text on photos", "Поиск по тексту на фото";
    find_text_note: "Part of AI search", "Работает вместе с ИИ-поиском";
    finds_content: "By content", "По содержимому";
    finds_text: "By text on photos", "По тексту на фото";
    tab_people: "People", "Люди";
    all_people: "All people", "Все люди";
    unseen: "Hidden", "Скрытые";
    hide_person: "Hide", "Скрыть";
    person_hidden: "Hidden", "Человек скрыт";
    person_shown: "Shown again", "Человек снова показан";
    face_names: "People on photos", "Имена людей на фото";
    face_names_note: "Frames around known faces", "Рамки у знакомых лиц";
    for_good: "Delete permanently", "Удалять безвозвратно";
    for_good_note: "Bypass the Recycle Bin", "Без перемещения в корзину";
    delete_forever: "Delete permanently", "Удалить безвозвратно";
    destroy_note: "This cannot be undone", "Восстановить файлы будет нельзя";
    destroy_alike_note: "Chosen automatically, there may be mistakes. This cannot be undone", "Выбраны автоматически, возможны ошибки. Восстановить будет нельзя";
    nameless: "No name", "Без имени";
    name_hint: "Add a name", "Добавить имя";
    count_people: "People", "Людей";
    photos: "photo|photos", "фото|фото|фото";
    nobody: "Nobody is on several photos", "Повторяющихся лиц не найдено";
    looking_people: "Looking for people…", "Поиск людей…";
    meeting_all: "Finding people on photos", "Поиск людей на фото";
    ask_people: "Group photos by people?", "Группировать фото по людям?";
    ask_people_note: "Model: 39 MB, offline. Faces stay on this computer", "Модель 39 МБ, без интернета. Лица остаются на компьютере";
    getting_people: "Downloading recognition of people", "Загрузка определения людей";
    model_people: "Recognition of people", "Определение людей на фото";
    about_text: "More languages, rotated text, exact symbols", "Больше языков, наклонный текст, точные символы";
    about_formulas: "Turns formulas on photos into LaTeX", "Переводит формулы с фото в LaTeX";
    about_eraser: "Fills in what was behind the object", "Дорисовывает фон на месте убранного объекта";
    about_cutter: "To remove, blur or replace the background", "Чтобы убрать, размыть или заменить фон";
    about_search: "Finds photos by description, and similar ones", "Находит фото по описанию и похожие кадры";
    about_people: "Groups photos by faces", "Группирует фото по лицам";
    without_people: "The faces found and the names will be deleted", "Найденные лица и имена будут удалены";
    to_bin: "To the Recycle Bin", "В корзину";
    ask_likeness: "Find similar photos?", "Искать похожие фото?";
    ask_likeness_note: "This needs the AI search model: 384 MB, offline", "Нужна модель ИИ-поиска: 384 МБ, без интернета";
    reading_all: "Recognizing text on photos", "Распознавание текста на фото";
    tab_photos: "Photos", "Фото";
    tab_map: "Map", "Карта";
    ask_map: "Get the map from the internet?", "Загружать карту из интернета?";
    ask_map_note: "openfreemap.org sees which places are viewed, not the photos", "openfreemap.org увидит открытые места карты, но не фото";
    show_map: "Show the map", "Показать карту";
    map_on: "Map from the internet", "Карта из интернета";
    map_on_note: "From openfreemap.org", "С сайта openfreemap.org";
    map_failed: "The map does not load. Trying again soon", "Карта не загружается. Скоро будет новая попытка";
    whole_map: "Whole map", "Вся карта";
    show_all_pins: "Show all photos", "Показать все фото";
    from_here: "Photos from here", "Фото отсюда";
    looking_places: "Looking for places in the photos…", "Ищу места в данных фото…";
    no_places: "No photo here tells where it was taken", "Ни в одном фото здесь не записано место";
    count_on_map: "On the map", "На карте";
    count_placeless: "without a place", "без места";
    tab_alike: "Similar", "Похожие";
    find_alike: "Find similar photos", "Найти похожие";
    alike_to: "Similar to", "Похожие на";
    keep_best: "Keep the best one", "Оставить лучшее";
    best: "Best", "Лучшее";
    choose_spare: "Select duplicates", "Выбрать лишние";
    chosen_alike: "Selected automatically, there may be mistakes. Check before deleting", "Выбрано автоматически, возможны ошибки. Проверьте перед удалением";
    delete_alike_note: "Chosen automatically, there may be mistakes. Undo: Ctrl+Z", "Выбраны автоматически, возможны ошибки. Отмена: Ctrl+Z";
    none_alike: "No similar photos found", "Похожих фото не найдено";
    looking_alike: "Comparing photos…", "Сравнение фото…";
    later: "Later", "Позже";
    scan_now: "Scan", "Сканировать";
    scanning: "Scanning photos", "Сканирование фото";
    scanned: "Scanning complete", "Сканирование завершено";
    nothing_new: "No new files", "Новых файлов нет";
    scan_pace: "Scanning speed, processor load", "Скорость сканирования";
    hide_card: "Hide", "Скрыть";
    clever_on: "AI search is on", "ИИ-поиск включён";
    clever_off: "AI search is off", "ИИ-поиск выключен";
    names_only: "Names only", "Только по именам";
    ask_networks: "Improve text recognition?", "Улучшить распознавание текста?";
    ask_networks_note: "More languages, rotated text, exact symbols. Offline", "Больше языков, наклонный текст, точные символы. Офлайн";
    as_it_is: "Keep as it is", "Оставить как есть";
    copy_markdown: "Copy as Markdown", "Копировать как Markdown";
    code_text: "Text in the code. Click to copy", "Текст в коде. Нажмите, чтобы копировать";
    even: "Loudness normalization", "Нормализация громкости";
    even_note: "Evens out the loudness of videos", "Выравнивает громкость видео";
    site_icons: "Icons of sites in QR codes", "Значки сайтов у QR-кодов";
    site_icons_note: "The site receives your IP address", "Сайт получит ваш IP до перехода";
    stored_originals: "Originals of edited photos", "Оригиналы изменённых фото";
    delete_stored: "Delete from the disk", "Удалить с диска";
    edit: "Edit", "Изменить";
    rotate: "Rotate", "Повернуть";
    delete: "Delete", "Удалить";
    print: "Print", "Печать";
    do_print: "Print", "Напечатать";
    printer: "Printer", "Принтер";
    printer_asked: "Asking the printer…", "Опрос принтера…";
    printer_silent: "The printer does not answer", "Принтер не отвечает";
    printer_setup: "Printer settings", "Параметры принтера";
    no_printers: "No printers", "Принтеров нет";
    no_printers_note: "Connect one in the settings of Windows", "Подключите принтер в параметрах Windows";
    add_printer: "Open the settings", "Открыть параметры";
    paper: "Paper", "Бумага";
    paper_kind: "Type of paper", "Тип бумаги";
    paper_lies: "Orientation", "Ориентация";
    paper_upright: "Portrait", "Книжная";
    paper_wide: "Landscape", "Альбомная";
    ink: "Colour", "Цвет";
    in_color: "Yes", "Есть";
    in_gray: "Grey", "Ч/б";
    quality_draft: "Fast", "Быстрая";
    quality_medium: "Normal", "Стандарт";
    quality_high: "High", "Высокое";
    print_fast: "Speed matters more than quality", "Приоритет скорости";
    print_borderless: "Up to the edge of the paper", "Печать без полей";
    copies: "Copies", "Копии";
    photo_size: "Size of the photo, cm", "Размер фото, см";
    whole_page: "Page", "Страница";
    on_paper: "On the paper", "На бумаге";
    fit_paper: "Fit", "Вписать";
    fill_paper: "Fill", "Заполнить";
    margins: "Margins, mm", "Поля, мм";
    cm: "cm", "см";
    sheets: "Sheets", "Листов";
    photo_on_paper: "Photo", "Фото";
    dots: "dots per inch", "точек на дюйм";
    enough_dots: "will be sharp", "будет чётко";
    few_dots: "will look blurred, choose a smaller size", "будет нечётко, лучше взять размер меньше";
    print_sending: "Sending to the printer…", "Отправка на печать…";
    print_sent: "Sent to the printer", "Отправлено на печать";
    print_failed: "Printing did not work", "Не удалось напечатать";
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
    counting: "Calculating…", "Вычисление…";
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
    opening_browser: "Opening the browser…", "Открытие браузера…";
    cast: "Show on a TV", "Показать на телевизоре";
    looking_for_devices: "Looking for devices…", "Поиск устройств…";
    no_devices: "No devices found. Search again", "Не найдено. Повторить поиск";
    wireless_display: "Wireless display (Miracast)", "Беспроводной дисплей (Miracast)";
    stop_casting: "Stop showing", "Остановить трансляцию";
    connecting: "Connecting", "Подключение";
    casting_to: "Casting to", "Трансляция";
    casting_stopped: "Casting stopped", "Трансляция остановлена";
    cannot_cast: "The TV does not support this file", "Телевизор не поддерживает этот файл";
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
    delete_note: "They will be moved to the Recycle Bin. Undo: Ctrl+Z", "Файлы будут перемещены в корзину. Отмена: Ctrl+Z";
    not_again: "Don’t ask again", "Больше не спрашивать";
    ask_delete: "Confirm deletion", "Подтверждать удаление";
    ask_delete_note: "When several files are selected", "При выборе нескольких файлов";
    restored: "Restored", "Восстановлено";
    cannot_restore: "The file is no longer in the Recycle Bin", "Файла уже нет в корзине";
    nothing_deleted: "There are no deleted files to restore", "Нет удалённых файлов для восстановления";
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
    saving: "Saving…", "Сохранение…";
    unsaved_drawing: "Close without saving?", "Закрыть без сохранения?";
    unsaved_note: "Your drawing will be lost", "Рисунок будет потерян";
    discard_drawing: "Discard the changes?", "Отменить изменения?";
    discard_note: "Your drawing will be lost. Press Esc to go back", "Рисунок будет потерян. Esc — вернуться";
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
    rescuing: "Recovering…", "Восстановление…";
    rescued: "Recovered", "Восстановлено";
    cannot_rescue: "The file could not be recovered", "Не удалось восстановить файл";
    only_sound: "This file only has sound", "В этом файле только звук";
    failed: "The action could not be completed", "Не удалось выполнить действие";
    cannot_open: "Can’t open this picture", "Не удалось открыть изображение";
    codec_hint: "This format may need a codec from the Microsoft Store", "Возможно, для этого формата нужен кодек из Microsoft Store";
    reading_text: "Recognizing text…", "Распознавание текста…";
    no_text: "No text found", "Текст не найден";
    no_text_note: "There are no letters or digits here that Mite could read", "Букв и цифр, которые Mite может прочитать, здесь нет";
    paragraphs: "paragraph|paragraphs", "абзац|абзаца|абзацев";
    formula: "Formula", "Формула";
    pick_first: "Select text or click a paragraph", "Выделите текст или нажмите на абзац";
    reading_formulas: "Recognizing formulas…", "Распознавание формул…";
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
    found_by_name: "By name", "По имени";
    found_by_text: "By text", "По тексту";
    found_nearly: "By text, not exactly", "По тексту, неточно";
    found_by_content: "By content", "По содержимому";
    looked_at: "scanned", "просканировано";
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
    icons: "Icons", "Иконки";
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
    autoplay: "Autoplay", "Автовоспроизведение";
    autoplay_note: "When a video is opened", "При открытии видео";
    icon_side: "Size of icons", "Размер иконок";
    default_volume: "Default volume", "Громкость по умолчанию";
    play: "Play", "Воспроизвести";
    pause: "Pause", "Пауза";
    mute: "Mute", "Выключить звук";
    unmute: "Unmute", "Включить звук";
    cannot_play: "Windows can’t play this video", "Windows не может воспроизвести это видео";
    minimize: "Minimize", "Свернуть";
    maximize: "Maximize", "Развернуть";
    unmaximize: "Restore", "Свернуть в окно";
    position: "Position in the video", "Позиция в видео";
    volume: "Volume", "Громкость";
    path: "Path", "Путь";
    name: "Name", "Имя";
    width: "Width", "Ширина";
    height: "Height", "Высота";
    more_copies: "More copies", "Больше копий";
    fewer_copies: "Fewer copies", "Меньше копий";
    is_on: "On", "Включено";
    is_off: "Off", "Выключено";
    crashed: "Mite closed because of an error last time", "В прошлый раз Mite закрылся из-за ошибки";
    crashed_note: "GitHub will open with a report that names no files", "Откроется GitHub с готовым отчётом, без имён файлов";
    report_it: "Report", "Сообщить";
    damaged_video: "The video is damaged", "Видео повреждено";
    empty_file: "The file is empty", "Файл пустой";
    unfinished_video: "The recording was cut off: the file lacks the part without which no program can open it", "Запись оборвалась: в файле нет части, без которой его не откроет ни одна программа";
    incomplete_video: "The file is incomplete, or it is not a video", "Файл неполный или это не видео";
    length: "Length", "Длительность";
    searching: "Searching for pictures…", "Поиск изображений…";
    no_pictures: "No pictures here", "Здесь нет изображений";
    no_date: "No date", "Без даты";
    settings: "Settings", "Настройки";
    language: "Language", "Язык";
    automatic: "System", "Системный";
    ui_scale: "Interface scale, %", "Масштаб интерфейса, %";
    text_scale: "Text size, %", "Размер текста, %";
    byte_units: "bytes|KB|MB|GB|TB", "байт|КБ|МБ|ГБ|ТБ";
    scheme: "Theme", "Тема";
    window_back: "Window background", "Фон окна";
    scheme_system: "System", "Системная";
    scheme_light: "Light", "Светлая";
    scheme_dark: "Dark", "Тёмная";
    scheme_system_note: "Like Windows", "Как в Windows";
    scheme_light_note: "Always light", "Всегда светлая";
    scheme_dark_note: "Always dark", "Всегда тёмная";
    wheel_leafs: "Browse with the wheel", "Перелистывание колесом";
    wheel_zooms_note: "Now: zoom; with Ctrl: browse", "Сейчас масштаб, с Ctrl листание";
    wheel_leafs_note: "With Ctrl: zoom", "С Ctrl масштаб";
    shades: "Backlight behind photos", "Подсветка фото";
    shades_note: "Shadow or light around them", "Тень или свет вокруг фото";
    rounded: "Rounded corners", "Скруглённые углы";
    rounded_note: "Slightly rounds the photo", "Небольшое скругление фото";
    bars: "Button layout", "Расположение кнопок";
    islands: "Islands", "Острова";
    islands_note: "Groups above and below", "Группы сверху и снизу";
    floating: "Floating bar", "Плавающая панель";
    floating_note: "A single panel over the photo", "Единая панель поверх фото";
    hide_bar: "Hide the bar", "Скрыть панель";
    show_bar: "Show the bar", "Показать панель";
    icons_by: "Icons by Icons8", "Иконки: Icons8";
    plain: "Plain", "Обычный";
    mica: "Mica", "Mica";
    mica_alt: "Mica Alt", "Mica Alt";
}

impl Strings {
    pub fn is_russian(&self) -> bool {
        std::ptr::eq(self, &RU)
    }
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
