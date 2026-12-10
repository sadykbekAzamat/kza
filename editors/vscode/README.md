# KZA Language for Visual Studio Code

Syntax highlighting and snippets for **[KZA](https://github.com/sadykbekAzamat/kza)** — an
open-source programming language with Kazakh syntax.

```kza
класс Адам {
    атау: мәтін;
    жас: бүтін;

    конструктор(атау: мәтін, жас: бүтін) {
        бұл.атау = атау;
        бұл.жас = жас;
    }

    сәлемБер() {
        жаз("Сәлем, " + бұл.атау);
    }
}

тұрақты адам = жаңа Адам("Қазақстан", 18);
адам.сәлемБер();
```

## Features

- A **▷ button** that runs the program (`kzrunb run`) in a terminal, saving it first; in its
  menu, **Build** makes an executable (`kzrunb build`). Also **F5**, the right-click menu and
  the command palette (`KZA: Іске қосу / Run`). Nothing to set up.
- With [`kzrunb`](https://github.com/sadykbekAzamat/kza#install) installed (the extension
  runs `kzrunb lsp`):
  - errors while you type, in Kazakh, with "did you mean" hints for misspelled names;
  - completion of keywords, built-in functions, methods and the program's own names; after
    `есеп.`, the names of a module (`жүкте "есеп.kza" ретінде есеп;`, KZA 0.9);
  - go to definition (F12), also into files loaded with `жүкте` and into modules
    (`есеп.қос`);
  - hover: what a keyword means, a function's parameters, a module's names;
  - formatting (Shift+Alt+F): indentation and spaces, as `kzrunb fmt`.
- Syntax highlighting for `.kza` files: keywords, types, classes, functions, methods,
  anonymous functions, modules (`ретінде`, `жаңа есеп.Санауыш`), built-in functions (drawing,
  windows, networking, the clipboard and the system, several windows, the camera and sound
  too), strings,
  numbers, comments and operators
- Highlighting of ` ```kza ` code blocks in Markdown files
- Snippets in Kazakh and English (type `класс` or `class`, `функция` or `fn`, …)
- Comment toggling (`Cmd+/` / `Ctrl+/`), bracket matching, auto-closing quotes and brackets,
  automatic indentation
- A file icon for `.kza` files

## Snippets

| Kazakh prefix   | English prefix | Inserts                      |
|-----------------|----------------|------------------------------|
| `айнымалы`      | `let`          | variable                     |
| `тұрақты`       | `const`        | constant                     |
| `тізім`         | `list`         | typed list variable          |
| `функция`       | `fn`           | function                     |
| `класс`         | `class`        | class with a constructor     |
| `конструктор`   | `ctor`         | constructor                  |
| `әдіс`          | `method`       | method                       |
| `егер`          | `if`           | `егер` block                 |
| `егерәйтпесе`   | `ifelse`       | `егер … әйтпесе` block       |
| `әзірге`        | `while`        | `әзірге` loop                |
| `үшін`          | `for`          | loop over a range            |
| `үшінәрбір`     | `foreach`      | loop over a list             |
| `байқа`         | `try`          | `байқа … ұста` block         |
| `сөздік`        | `dict`         | dictionary variable          |
| `мұрагер`       | `extends`      | class with a parent class    |
| `интерфейс`     | `interface`    | interface                    |
| `жаз`           | `print`        | `жаз(...)`                   |
| `анонимді`      | `lambda`       | `функция(...) { }` as a value |
| `терезе`        | `window`       | a window and its frame loop  |
| `қосымша`       | `app`          | an app with widgets (`@терезе`) |
| `батырма`       | `button`       | a button (`@терезе`)         |
| `желі`          | `http`         | fetch JSON, catching errors (`@желі`) |
| `фонда`         | `background`   | a request in the background (`@желі`) |
| `json`          | `json`         | parse JSON (`@json`)         |
| `мәзір`         | `menu`         | a menu (`@терезе`)           |
| `сұрақ`         | `confirm`      | ask «Иә / Жоқ» (`@терезе`)   |
| `өз_тақырыбы`   | `titlebar`     | the window's own title bar (`@терезе`) |
| `айналма`       | `scroll`       | a scroll area (`@терезе`)    |
| `баптаулар`     | `settings`     | settings kept between runs (`@баптаулар`) |
| `ашу`           | `open`         | the «Open» dialog            |
| `модуль`        | `module`       | load a file as a module (`ретінде`) |
| `буфер`         | `clipboard`    | write and read the clipboard |
| `қолжетімді`    | `reachable`    | is there a network, does a server answer (`@желі`) |
| `аргументтер`   | `args`         | the program's arguments      |
| `жүйе_туралы`   | `sysinfo`      | the system, battery, screen, memory, disk |
| `таймер`        | `timer`        | a function every second (`@терезе`) |
| `терезе_аш`     | `window2`      | another window and its frame loop |
| `модаль`        | `modal`        | a window the others wait for (`@терезе`) |
| `камера`        | `camera`       | a camera shown live, a snapshot (`@терезе`) |
| `дыбыс_жазу`    | `record`       | record the microphone, play it back |
| `бейне`         | `video`        | record the camera with sound (`.mov`) |

## Running KZA programs

Press **▷** (top right of a `.kza` file) or **F5**: the program runs in the **KZA** terminal,
in its own folder, and a program that reads input (`оқы()`) reads it there. **Build** in the
▷ menu makes an executable. Both need the `kzrunb` command from the
[KZA repository](https://github.com/sadykbekAzamat/kza#quick-start); the same in a terminal:

```bash
kzrunb run main.kza
```

## Contributing

The extension lives in
[`editors/vscode`](https://github.com/sadykbekAzamat/kza/tree/main/editors/vscode) of the
KZA repository. Issues and pull requests are welcome.

## License

[MIT](https://github.com/sadykbekAzamat/kza/blob/main/LICENSE)

## Settings

| Setting             | Default  | Meaning                                              |
|---------------------|----------|------------------------------------------------------|
| `kza.server.enable` | `true`   | Run the language server (`kzrunb lsp`)               |
| `kza.server.path`   | `kzrunb` | The `kzrunb` program, a full path if not on the PATH |

Without `kzrunb`, highlighting and snippets work as before; the extension says once where to
get `kzrunb`.

## Publishing (for maintainers)

```bash
npx @vscode/vsce package                                # kza-language-<version>.vsix
npx @vscode/vsce publish -p <Marketplace token>          # Visual Studio Marketplace
npx ovsx publish kza-language-<version>.vsix -p <token>  # Open VSX (Cursor, VSCodium, …)
```

`node test/client.test.js` (with `KZRUNB=path/to/kzrunb`) tests the language client without
VS Code.
