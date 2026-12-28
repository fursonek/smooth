# Изменения

То, что находится под версией здесь, становится текстом её выпуска и тем, что программа показывает перед обновлением. Поэтому написано для тех, кто использует Smooth: что они заметят, простыми словами.

## 0.7.3

Сборка для Windows 11 x64.

- Исправлено: если в режиме Peek перетащить капсулу в другое место и открыть панель, панель открывалась там, где капсулу оставили. Теперь капсула возвращается на своё место и панель открывается только там.

## 0.7.2

Сборка для Windows 11 x64.

- Стрелка панели трея теперь всегда остаётся на месте, даже когда в панели есть значки. Перетаскивать иконки из трея в панель можно в любой момент.

## 0.7.1

Сборка для Windows 11 x64.

- Исправлено перетаскивание плиток по панели: с версии 0.6.8 острова, в том числе панель трея, не двигались. Теперь они снова перетаскиваются.

## 0.7.0

Сборка для Windows 11 x64.

- Новая маленькая плитка «Свернуть все окна»: первое нажатие сворачивает все окна на этом экране, второе возвращает их. Включается в настройках, раздел «Панель» → «Острова».
- Панель трея теперь можно перетаскивать по панели, как остальные острова, даже когда в ней есть значки.

## 0.6.9

Сборка для Windows 11 x64.

- Когда в центральной капсуле нет активности, вместо приветствия там показываются время, дата и язык ввода. Когда появляется музыка, таймер или другое уведомление, они возвращаются на своё место в правой группе значков.
- В буфере обмена кнопки «Показать всё» и «Очистить всё» закреплены сверху и остаются на месте при прокрутке списка.
- В уведомлениях кнопка «Очистить всё» тоже закреплена сверху, а не под списком.
- Язык ввода в капсуле обновляется сразу при переключении, в том числе когда панель свёрнута.

Для пробного запуска рядом с панелью задач Windows используй `smooth.exe --try`. Файл без цифровой подписи.

## 0.6.8

Сборка для Windows 11 x64.

- Капсулу Peek можно перетаскивать в любое место своего монитора; после раскрытия или сворачивания она плавно возвращается на обычное место.
- После перетаскивания капсулы панель не раскрывается, пока курсор не покинет её, а следующее обычное наведение на край снова работает с прежней задержкой.
- Закреплённые иконки области уведомлений перетаскивают всю группу по панели, меняя её место; щелчки, контекстные меню и перетаскивание в лоток работают как раньше.

Для пробного запуска рядом с панелью задач Windows используй `smooth.exe --try`. Файл без цифровой подписи.

## 0.6.7

Сборка для Windows 11 x64 из форка 21hasselhoff-dev/smooth_ru.

- Peek работает отдельно на каждом мониторе. Для раскрытия наведи курсор на край панели на 150 мс.
- При сворачивании окно следует за значком приложения. Если значок скрыт, Smooth пропускает перелёт.
- В режиме капсулы уведомления остаются в правом нижнем углу.

Для пробного запуска рядом с панелью задач Windows используй `smooth.exe --try`. Файл без цифровой подписи. Автообновления по-прежнему проверяют оригинальный репозиторий mlotov/smooth_ru.

## 0.6.6

### Changed

- Minimising a window now flies the live window, drawn by Windows, into its icon instead of a frozen snapshot; restoring grows a sharp still of the window out of the icon into its own rectangle. Full-screen windows, apps without an icon on the bar, and windows that cannot be drawn simply use the system behaviour, with no fake outline card.
- The flight is short, about 220 ms at normal speed. It speeds up into the icon on the way in, starts fast and settles on the way out, and no longer fades in as a ghost. A restore hides the real window for the flight and shows it where the growing picture lands, so there is no double image.
- Smooth's flight replaces the Windows minimize/restore animation instead of playing on top of it: while "The app icon" is on, the system transition is turned off for ordinary windows and turned back on when the setting goes off or Smooth exits.

## 0.6.5

### New

- Minimised windows fly to their own app cell on the Smooth bar, and restored windows start from that same cell, instead of the middle of the screen. The target is the cell's real position, on the monitor the window is on, and it follows the cell when islands are rearranged. Full-screen windows and apps without a cell on the bar are left to the system, and reduced motion skips the long flight.
- Settings gain two separate groups: "Minimize and restore" (icon or the middle of the screen) and "Bottom bar, panel and notifications" (bar layer and where notifications appear). "Back to how it was" restores only those two groups and leaves every other setting untouched. Older config files load unchanged.
- Peek mode for the bar: three settings (Normal/Auto/Peek) plus "Hide in full-screen windows". In Auto mode, the bar stays as a small pill until hovered; in Peek mode, only the central pill stays permanently, hovering the bottom edge reveals the full bar. Minimised apps in Peek skip the flight animation since their cell is hidden.

### Changed

- The "Hide by itself" setting is replaced by the Peek mode. Older config files map "never" to Normal and "when in the way" or "always" to Auto; every other setting stays.

## 0.6.4

### New

- Notifications appear in the lower right corner of the monitor, stacked from its physical edge, as if the Windows taskbar did not exist for them: hiding, showing or resizing the taskbar changes nothing. Smooth's own bar pushes the stack up only when it really stands at the bottom of that screen.
- Several notifications stack at once (up to five), newest in the corner, older ones above it; long text is capped with an ellipsis and never leaves the screen.
- A notification about a new version carries an "Update now" button; a click on any card opens its sender, the T3 Code thread or the update page.

### Changed

- The bar is a floating layer, not a reserved band: Smooth registers no app bar, so a maximised browser or other ordinary window keeps the full height of the monitor down to its physical lower edge and no black strip is left where the Windows taskbar used to be.
- The "Keep space for the bar" setting is gone with its config key; older config files load unchanged.
- Settings, Notifications: "Show in the corner" instead of "Show in the pill".

### Fixed

- Notification cards are placed from the monitor's own corner with its own DPI, so two monitors at different scale do not shift them.

## 0.6.3

### New

- A design system for Smooth: tokens, component states, motion and accessibility, with dark and light renders of the main views, in docs/DESIGN-SYSTEM.md.

### Fixed

- Descriptions in Settings wrap onto a second line instead of being cut off, so long Russian and English texts are shown in full.

## 0.6.2

### New

- The Settings panel can be dragged by its title to wherever it suits: it stays there between redraws and page changes, never leaves the screen or goes under the bar, and Escape during a drag puts it back.

### Changed

- Polish is gone from the interface: English and Russian only. A config saved with language = "pl" falls back to Automatic and keeps every other setting.

### Fixed

- Dates are read strictly: 2026-01-01junk and other trailing text is no longer taken as a date.
- A broken or extreme repeat rule in a calendar (huge INTERVAL, COUNT or UNTIL) no longer crashes the shell or runs on without a bound.
- The taskbar marker is kept until the taskbar is actually back, so a slow Explorer or a crash cannot leave the taskbar hidden.
- Clipboard text and pictures are size-checked before anything is copied, so a huge block cannot make Smooth allocate without limit.
- Keyboard layout and window colouring are only polled while they are on screen.

## 0.6.1

### Новое

- Файлы можно перетаскивать из панели «Файлы» в другие программы, а файлы, брошенные на окно, попадают в открытую папку.
- Страница «Панель управления» в параметрах Windows, с классическими категориями, которые открывают соответствующую страницу Smooth или параметры Windows.

## 0.6.0

### Новое

- Файловый менеджер внутри Smooth, в стиле жидкого стекла: навигация, хлебные крошки, назад и вперёд, быстрый доступ, диски, поиск, сортировка, списки и сетка, копирование, перемещение, переименование, удаление в корзину, новые папки и свойства файлов.
- Параметры Windows внутри Smooth: категории, поиск, настоящие переключатели для тёмной темы, прозрачности, анимаций, скрытых и системных файлов, расширений, скорости мыши и клавиатуры. Изменения применяются к Windows сразу.
- Папки можно открывать из Smooth вместо Проводника: поиск и Пуск открывают их в панели «Файлы». Кнопки параметров Windows в Пуске, быстрых настройках и на главной открывают новую панель.

### Изменено

- Оболочка собирается инструментами MSVC; GNU-инструментарий не используется.

## 0.5.5

### Новое

- Другие окна окрашиваются так же, как Smooth: заголовки, рамки и текст каждого открытого окна берут цвета текущей темы. Проводник и Параметры переключаются между тёмным и светлым вместе со Smooth. Переключатель в Настройках, Внешний вид, «Оформлять все окна»; когда Smooth завершается, прежний вид Windows возвращается.

## 0.5.4

### Новое

- Панель трея слева от часов. Перетащите любую иконку трея на неё из списка иконок трея или из фоновых иконок, и она останется на панели. Правый клик по закреплённой иконке и выбор «Убрать с панели» снимает её.

## 0.5.3

### Исправлено

- Отметка рядом с часами показывает раскладку клавиатуры в использовании (РУС / ENG / POL и другие, установленные в Windows), а не язык интерфейса. Клик переключает на следующую раскладку; наведение перечисляет установленные в Windows.

## 0.5.2

### Новое

- Панель показывает язык, на котором говорит, РУС / POL / ENG, рядом с часами в стиле Windows. Клик открывает настройку языка.

## 0.5.1

### Новое

- Интерфейс говорит по-русски. Выберите «Русский» в Настройки → Общие → Язык или дайте ему следовать Windows.
- Даты, множественное число, числа и быстрое добавление работают и по-русски: «Стоматолог завтра в 15:30», «1 ч 30 мин».
- Обновления приходят из выпусков этого форка.

## 0.5.0

### Новое

- Иконки программ в фоне можно закрепить на панели. Выберите «Закрепить иконки» в быстрых настройках или зайдите в Настройки → Панель → Иконки трея.
- При панели на каждом экране каждая может показывать только приложения, у которых есть окно там. Это «Открытые приложения» в Настройки → Панель.
- Панели могут плавать рядом с панелью, так что ничего на ней не сдвигается при их открытии. Включите «Плавающие панели» в Настройки → Панель.
- Превью проигрывателя имеет кнопки «предыдущий», «пауза» и «следующий», и они доходят до того проигрывателя и ни до какого другого.
- Громкость каждого приложения — в один клик: стрелка рядом с громкостью в быстрых настройках.
- Размер иконок приложений на панели можно выбрать, от 16 до 32 пикселей.
- Средний клик может закрывать приложение вместо открытия нового окна. Переключатель для этого в Настройки → Панель.
- Остров диска может показывать, насколько диск занят, а не свободное место.
- Акцент может быть таким же, как в Windows. Он также следует за программами с движущимися обоями, когда те его задают.
- Яркость экрана, показывающего HDR, можно менять.

### Лучше

- Поиск находит файлы на всех дисках, когда Windows настроено их индексировать.
- Новые программы появляются в Пуске через секунды, а удалённые покидают его.
- Клик по уведомлению открывает то, о чём оно, когда программа говорит, где это.
- Панель уступает место большему числу игр, не только из Steam.
- Другая вкладка или другая страница настроек меняет только новое, а остальное больше не мигает. Изменение цвета или размера больше не возвращает вас наверх страницы.
- Иконки в области уведомлений чёткие.
- Картинка обоев заменяет стекло в Windows 10, а иконки там больше не пустые рамки. Smooth всё ещё сделан для Windows 11.

### Исправлено

- SourceTree и другие программы, показывающие прогресс на панели задач, больше не падают при старте.
- Меню иконок в фоне остаются открытыми, а панель больше не закрывает их последние пункты.
- Закреплённые профили Chrome и Brave имеют собственную иконку, открываются и держат свои окна при себе.
- Панель возвращается поверх развёрнутых окон, которые рисуют собственный заголовок.
- Программы, приглушающие экран или рисующие на нём, больше не убирают панель.
- Alt+Tab переходит к предыдущему окну, даже если указатель лежит над другим.
- Выключение панели на других экранах больше не роняет Smooth, когда настройки открыты на одном из них.
- Ноутбук рядом с большим экраном возвращает яркость, а экран, который нельзя приглушить, больше не приглушает другой.
- События, созданные в других часовых поясах, показываются в правильное время. События по будням держатся подальше от выходных, а те, что задают длину, имеют её.
- «timer 1.5h» идёт час и тридцать минут, а не пятнадцать часов.
- Снимок экрана влетает в капсулу один раз, а не дважды.
- Превью цвета остаётся в поле зрения, пока вы его выбираете.

Большую часть этого сделали люди, присоединившиеся с прошлой версии. Спасибо @yanexx01, @W4L0KI, @marotherwise, @ardakrt, @till-tus, @AetherLapse, @usopp-sama, @VitorAf0nso, @desmonub, @juminai, @MihCWats, @samu-el, @Kukzze, @yrCodem, @uqruu8, @arex6240, @Jnyananjan, @dlndaii, @n3vzery, @electr0x0 и всем, кто записал, что пошло не так!

## 0.4.1

### Исправлено

- Развёрнутые окна заканчиваются там, где начинается панель. Место для панели раньше не резервировалось, так что она закрывала их край.
- Закреплённые программы вроде Steam и Proton VPN возвращают иконку и открываются по клику.
- Иконки программ в фоне остаются в списке. Некоторые из них, Proton VPN в их числе, пропадали через мгновение.
- Окна программ, работающих от имени администратора, возвращаются, когда по ним кликают на панели.
- Закрепления сохраняют порядок, который у них был на панели задач Windows, даже если часть программ уже открыта.
- Smooth больше не закрывается сразу после старта на некоторых версиях Windows, когда есть несколько уведомлений.
- Панель больше не ждёт ответа от панели задач Windows. Это могло её зависать, особенно на старых версиях Windows 11.
- События, повторяющиеся каждый месяц, показывают все свои даты, и «второй вторник» или «последний рабочий день» понимаются.

### Лучше

- Win+B переходит к иконкам программ в фоне. Стрелки двигаются между ними, а Shift+F10 или клавиша меню открывает их меню.

Большая часть этого — от людей, нашедших причину или приславших исправление. Спасибо @sakazux, @sh-ayu, @pyrosensei, @pabloescobar-reborn, @sivasaiboggu и @MortezaFp!

## 0.4.0

### Новое

- Win+V открывает то, что вы скопировали: тексты, ссылки, цвета, файлы и картинки, достаточно крупные, чтобы их увидеть. Печатайте для поиска, а Enter вставляет прямо туда, где вы печатали. То, что нужно часто, можно сохранить навсегда.
- Снимок экрана влетает в капсулу и ждёт там несколько секунд. Перетащите его в чат или папку, или наведите для подробного просмотра и рисования на нём. Он исчезает сам и остаётся в списке. Если не хотите его видеть, есть переключатель в *Настройки → Уведомления*.
- Всё из списка можно перетащить в любую программу.

### Лучше

- Панель больше не выезжает поверх игры или видео в полном экране, когда указатель доходит до края экрана.

## 0.3.1

### Лучше

- Программа, запущенная из Пуска, поиска или с панели, получает клавиатуру сразу. Раньше часто приходилось сначала кликнуть в неё, особенно с браузерами.

## 0.3.0

### Новое

- Меню приложения в Пуске и поиске открывает расположение его файла и удаляет его после вопроса. У приложений из Store там же есть путь к их настройкам.
- Меню приложения на панели тоже открывает расположение его файла.

### Лучше

- Меню над панелью матовые, так что текст под ними больше не просвечивает.

## 0.2.0

Первая версия для скачивания и первая, которая может заменить себя следующей.

### Новое

- Smooth ищет новые версии. Капсула говорит, когда появилась, клик показывает, что нового, и ещё один клик приносит её. Если новая версия не запускается, на место встаёт старая.
- Окна можно перемещать, перетаскивая их превью из панели, в том числе на другой экран.
- Агенты T3 Code могут высказаться в капсуле, когда им нужен ответ. Выключено, пока не включите под Уведомления.
- Приложения, найденные поиском, можно закрепить в Пуске.

### Лучше

- Alt+Tab раскладывает окна шире, чем выше, так что два или три оказываются рядом.
- Панель, которая скрывается, возвращается быстрее и расходится оттуда, где указатель.
- Лимиты ИИ занимают меньше места: маленькие кольца на панели, всё остальное после клика.
