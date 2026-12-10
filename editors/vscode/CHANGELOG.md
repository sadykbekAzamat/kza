# Changelog

## 0.10.2

- A ▷ button for `.kza` files: «Іске қосу / Run» runs the program (`kzrunb run`) in the KZA
  terminal, in the program's folder, after saving it; «Құрастыру / Build» builds it
  (`kzrunb build`). Also F5, the editor's and the explorer's menus and the command palette
  (`KZA: Іске қосу`). Nothing to set up; the command line suits bash, zsh, PowerShell and cmd.
  Without `kzrunb`, the button says where to get it.
- With the Code Runner extension, its ▷ runs `.kza` files too (`kzrunb run`).

## 0.10.1

- KZA 0.10.1: `класс` is highlighted as the word for a class (`класс Ит: Жануар`), and so is the
  earlier `сынып`; the snippet `класс` / `class` (also `сынып`) writes `класс`

## 0.10.0

- KZA 0.10, timers and several windows: highlighting for `терезе_аш`, `терезені_таңда`,
  `таңдалған_терезе`, `белсенді_терезе`, `терезе_жап`, `терезе_суретін_сақта`; `жаңа Терезе`,
  `жаңа КамераКөрінісі`, `Таймер` as classes
- KZA 0.10, the camera and sound: highlighting for `камералар`, `камера_қос`, `камера_тоқтат`,
  `суретке_түсір`, `микрофон_жазу`, `жазуды_тоқтат`, `жазып_жатыр_ма`, `дыбыс_деңгейі`,
  `дыбыс_ойнат`, `дыбысты_тоқтат`, `бейне_жазу`
- New snippets: `таймер` / `timer` (a function every second, `@терезе`), `терезе_аш` /
  `window2` (another window and its frame loop), `модаль` / `modal` (a window the others
  wait for, `@терезе`), `камера` / `camera` (a camera shown live and a snapshot),
  `дыбыс_жазу` / `record` (record the microphone, play it back), `бейне` / `video` (record
  the camera with sound into a `.mov`)
- With `kzrunb` 0.10: completion, hover and checks know the new built-ins and classes

## 0.9.0

- KZA 0.9, modules: `жүкте "есеп.kza" ретінде есеп;` is highlighted (`ретінде` as a keyword
  there only, the module's name), so is `жаңа есеп.Санауыш(...)`
- With `kzrunb` 0.9: completion after `есеп.` offers the module's names (not its `жеке`
  ones), go to definition (F12) and hover reach into the module's file
- KZA 0.9, the clipboard: highlighting for `буферден_оқы`, `буферге_жаз`
- New snippets: `модуль` / `module` (load a file as a module), `буфер` / `clipboard`
- KZA 0.9, the system: highlighting for `батарея_деңгейі`, `қуатқа_қосулы_ма`, `желі_бар_ма`,
  `жүйе_нұсқасы`, `жүйе_тілі`, `компьютер_аты`, `пайдаланушы_аты`, `экран_ені`,
  `экран_биіктігі`, `процессор_саны`, `жад_көлемі`, `бос_орын`, `аргументтер`,
  `орта_айнымалысы`, `жүйеде_аш`
- New snippets: `қолжетімді` / `reachable` (is there a network, does a server answer),
  `аргументтер` / `args` (the program's arguments), `жүйе_туралы` / `sysinfo`

## 0.8.0

- KZA 0.8, networking: highlighting for `желі_сұрау`, `желі_бастау`, `желі_дайын_ба`,
  `желі_нәтиже`, `адрес_кодта`, `json_бөлшектер`, `json_тырнақта`
- New snippets: `желі` / `http` (fetch JSON with `json_ал`, catching errors), `фонда` /
  `background` (a request in the background with its handlers), `json` (parse JSON)
- KZA 0.8, desktop applications: highlighting for pictures (`сурет_сал`, `сурет_ені`,
  `сурет_биіктігі`), clipping (`қию`, `қиюды_тоқтат`), the right button
  (`тінтуір_оң_басылды`), the window (`терезе_атауы`, `терезе_кішірейт`, `терезе_үлкейт`,
  `терезе_сүйре`, `терезе_қараңғы`, `терезе_жақтаусыз`), `жүйе`, files and folders
  (`деректер_бумасы`, `бума_жаса`, `бума_тізімі`, `бума_ма`, `файл_жой`, `файл_атын_өзгерт`,
  `файл_өлшемі`, `жол_біріктір`, `бағдарлама_бумасы`) and dialogs (`файл_ашу_терезесі`,
  `файл_сақтау_терезесі`, `бума_таңдау_терезесі`)
- New snippets: `мәзір` / `menu`, `сұрақ` / `confirm`, `өз_тақырыбы` / `titlebar`, `баптаулар`
  / `settings`, `ашу` / `open` (the «Open» dialog), `айналма` / `scroll` (a scroll area)

## 0.7.0

- KZA 0.7: highlighting for the drawing and window built-ins (`терезе`, `кадр`, `оқиға_күт`,
  `фон`, `тіктөртбұрыш`, `шеңбер`, `сызық`, `мәтін_сал`, `тінтуір_х`, `перне_басылды`, …)
  and for anonymous functions `функция(х: бүтін) { … }` (their parameters are no longer
  coloured as types)
- New snippets: `терезе` / `window` (a window and its frame loop), `қосымша` / `app` (an app
  with the `@терезе` widgets), `батырма` / `button`, `анонимді` / `lambda`
- The snippet table in this README lists every snippet

## 0.6.0

- Language features through the KZA language server (`kzrunb lsp`, KZA 0.6): errors while
  typing with "did you mean" hints, completion, go to definition, hover and formatting.
  Settings `kza.server.enable` and `kza.server.path`. The client is part of the extension
  (no other packages); without `kzrunb` the extension works as before.

## 0.5.0

- KZA 0.5: highlighting for `интерфейс`, `негіз`, the parents after `сынып Атауы:` and the
  member modifiers `жеке` (private) and `ортақ` (static)
- New snippets: `мұрагер` / `extends` (a subclass) and `интерфейс` / `interface`

## 0.4.0

- KZA 0.4: highlighting for `байқа`, `ұста`, `лақтыр` (catching errors), `жүкте` (loading
  another file) and the dictionary type `сөздік<K, V>`
- New snippets: `байқа` / `try` (try … catch) and `сөздік` / `dict`

## 0.3.0

- Highlighting for the standard library's functions (KZA 0.3): `кездейсоқ`, `уақыт`, `күт`,
  `түбір`, `дәреже`, `модуль`, `ең_кіші`, `ең_үлкен`, `дөңгелекте`, `бүтін_бе`, `бөлшек_пе`,
  `файл_оқы`, `файл_жаз`, `файл_қос`, `файл_бар_ма`

## 0.2.0

- Highlighting for typed lists `тізім<T>` and function types `функция(T): R` (KZA 0.2)
- New snippet: `тізім` / `list` — a typed list variable

## 0.1.0

- Syntax highlighting for `.kza` files
- Highlighting of ` ```kza ` code blocks in Markdown
- Snippets in Kazakh and English
- Comment toggling, bracket matching, auto-closing pairs, indentation rules
- File icon for `.kza` files
