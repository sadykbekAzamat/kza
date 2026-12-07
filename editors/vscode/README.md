# KZA Language for Visual Studio Code

Syntax highlighting and snippets for **[KZA](https://github.com/sadykbekAzamat/kza)** — an
open-source programming language with Kazakh syntax.

```kza
сынып Адам {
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

- Syntax highlighting for `.kza` files: keywords, types, classes, functions, methods,
  strings, numbers, comments and operators
- Highlighting of ` ```kza ` code blocks in Markdown files
- Snippets in Kazakh and English (type `сынып` or `class`, `функция` or `fn`, …)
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
| `сынып`         | `class`        | class with a constructor     |
| `конструктор`   | `ctor`         | constructor                  |
| `әдіс`          | `method`       | method                       |
| `егер`          | `if`           | `егер` block                 |
| `егерәйтпесе`   | `ifelse`       | `егер … әйтпесе` block       |
| `әзірге`        | `while`        | `әзірге` loop                |
| `үшін`          | `for`          | loop over a range            |
| `үшінәрбір`     | `foreach`      | loop over a list             |
| `жаз`           | `print`        | `жаз(...)`                   |

## Running KZA programs

This extension provides editor support only. To run programs, install the `kzrunb` command
from the [KZA repository](https://github.com/sadykbekAzamat/kza#quick-start):

```bash
kzrunb run main.kza
```

## Contributing

The extension lives in
[`editors/vscode`](https://github.com/sadykbekAzamat/kza/tree/main/editors/vscode) of the
KZA repository. Issues and pull requests are welcome.

## License

[MIT](https://github.com/sadykbekAzamat/kza/blob/main/LICENSE)
