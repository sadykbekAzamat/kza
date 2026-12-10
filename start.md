# KZA Language — Open Source Programming Language

**Created by KZ Beta**

> A modern, open-source programming language with Kazakh syntax, object-oriented programming, and native machine-code compilation.

**Project name:** KZA Language  
**File extension:** `.kza`  
**Compiler / CLI:** `kzrunb`  
**Implementation language:** Rust  
**Compiler backend:** LLVM  
**License:** MIT  
**Organization:** KZ Beta

---

# 1. О проекте

**KZA Language** — современный язык программирования с открытым исходным кодом, разрабатываемый компанией KZ Beta.

Цель проекта — создать самостоятельный, мощный, понятный и удобный язык программирования с современным синтаксисом, полноценной объектно-ориентированной моделью и возможностью компиляции непосредственно в машинный код.

KZA объединяет простоту написания программ, выразительность современного синтаксиса и производительность нативных приложений.

Проект создаётся как независимая технологическая экосистема, доступная разработчикам со всего мира.

Мы хотим, чтобы программирование стало доступнее, а казахский язык получил полноценное место в современной IT-индустрии.

# 2. Основная философия

KZA создаётся вокруг следующих принципов:

1. **Simplicity** — простой и понятный синтаксис.
2. **Performance** — нативная компиляция и эффективное использование ресурсов компьютера.
3. **Object-Oriented Programming** — полноценная объектно-ориентированная модель.
4. **Cross-platform** — поддержка Windows, Linux и macOS.
5. **Open Source** — открытый исходный код и возможность участия сообщества.
6. **Developer Friendly** — удобные инструменты, документация, библиотеки и среда разработки.
7. **Kazakh Language Innovation** — развитие казахского языка в сфере технологий.

# 3. Синтаксис языка

KZA будет иметь современный, лаконичный синтаксис, знакомый разработчикам современных языков программирования.

При этом язык получит собственные ключевые слова и самостоятельную спецификацию.

Пример:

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

Это демонстрационный вариант будущего синтаксиса.

Язык должен поддерживать:
- Переменные и константы.
- Функции и методы.
- Классы и объекты.
- Наследование.
- Инкапсуляцию.
- Полиморфизм.
- Абстракцию.
- Интерфейсы.
- Статические методы.
- Generics.
- Строгую типизацию.
- Асинхронное программирование.
- Модули и пространства имён.
- Обработку исключений.
- Коллекции и структуры данных.

# 4. Технологическая архитектура

KZA будет иметь собственный компилятор, написанный на Rust, с использованием LLVM для генерации нативного машинного кода.

### Compilation Pipeline

```text
Source Code
    |
    v
  Lexer
    |
    v
  Parser
    |
    v
  AST
    |
    v
  Semantic Analysis
    |
    v
  Type Checker
    |
    v
  Intermediate Representation
    |
    v
  LLVM Backend
    |
    v
  Native Machine Code
    |
    v
  Executable Application
```

### Основные технологии

| Component | Technology |
|---|---|
| Compiler | Rust |
| Backend | LLVM |
| Parser | Custom Parser |
| Lexer | Custom Lexer |
| Type System | Custom Type System |
| Intermediate Representation | LLVM IR |
| Native Code Generation | LLVM |
| CLI | Rust |
| Package Manager | KZA Packages |
| Editor Support | VS Code Extension |

# 5. Нативная компиляция

Одной из главных особенностей KZA станет возможность создавать настоящие исполняемые программы.

Исходный код `.kza` будет преобразовываться в машинный код через LLVM.

Цель — предоставить возможность создавать приложения, которые не требуют установленного компилятора KZA или среды разработки для запуска.

Предполагаемые форматы:

| Platform | Executable |
|---|---|
| Windows x64 | `.exe` |
| Windows ARM64 | Native executable |
| Linux x64 | ELF |
| Linux ARM64 | ELF |
| macOS Intel | Mach-O |
| macOS Apple Silicon | Mach-O ARM64 |

Каждая платформа будет получать отдельную сборку.

# 6. Cross-platform Development

KZA планируется развивать как кроссплатформенный язык.

Основные целевые направления:

- Desktop Applications.
- Backend Development.
- CLI Applications.
- System Programming.
- Network Applications.
- Server Development.
- Developer Tools.
- High-performance Applications.

В дальнейшем планируется расширить возможности языка для разработки мобильных и других типов приложений.

# 7. KZA Ecosystem

KZA — это не только язык программирования. Это будущая экосистема инструментов для разработчиков.

### KZA Compiler

Основной компилятор, который преобразует исходный код `.kza` в нативные исполняемые программы.

### KZRUNB

Командная строка для работы с языком.

Примеры:

```bash
kzrunb --version

kzrunb new my-project

kzrunb run main.kza

kzrunb build main.kza
```

### KZA Packages

Собственный менеджер пакетов и библиотек.

Предполагаемый интерфейс:

```bash
kzrunb install http
kzrunb install database
kzrunb install json
```

### KZA Studio

Будущая интегрированная среда разработки с:
- Подсветкой синтаксиса.
- Автодополнением.
- Проверкой ошибок.
- Отладчиком.
- Управлением проектами.
- Инструментами компиляции.

### KZA Standard Library

Стандартная библиотека языка, содержащая инструменты для:
- Работа с файлами.
- Строки и коллекции.
- Математика.
- Дата и время.
- Сетевые соединения.
- Потоки и асинхронность.
- Работа с операционной системой.

# 8. Open Source

KZA будет развиваться как Open Source проект.

Мы хотим создать международное сообщество разработчиков, которые смогут участвовать в развитии языка.

Открытый исходный код позволит:
- Изучать внутреннее устройство компилятора.
- Предлагать новые возможности.
- Исправлять ошибки.
- Разрабатывать библиотеки.
- Создавать инструменты разработки.
- Участвовать в развитии документации.
- Предлагать улучшения синтаксиса.

**Our goal is to build a programming language together with the developer community.**

# 9. Доступность и распространение

Планируется предоставить простой способ установки KZA на основные операционные системы.

### macOS

```bash
brew install kz-beta/kza/kzrunb
```

### Windows

Планируется установка через Windows Package Manager и отдельный установщик.

### Linux

Планируется поддержка:
- Debian / Ubuntu (`.deb`).
- Fedora (`.rpm`).
- Arch Linux.
- Универсальных бинарных файлов.

Для каждой платформы будут публиковаться готовые релизы.

# 10. Roadmap

### Phase 1 — Foundation

- [ ] Определение спецификации языка.
- [ ] Проектирование синтаксиса.
- [ ] Разработка Lexer.
- [ ] Разработка Parser.
- [ ] AST.
- [ ] Базовая система типов.
- [ ] Простые выражения и функции.

### Phase 2 — Object-Oriented Programming

- [ ] Классы и объекты.
- [ ] Конструкторы.
- [ ] Наследование.
- [ ] Инкапсуляция.
- [ ] Полиморфизм.
- [ ] Интерфейсы.
- [ ] Generics.

### Phase 3 — LLVM Compiler

- [ ] LLVM Integration.
- [ ] Intermediate Representation.
- [ ] Native Code Generation.
- [ ] Memory Management.
- [ ] Runtime.
- [ ] Error Handling.
- [ ] Compiler Optimization.

### Phase 4 — Developer Experience

- [ ] KZRUNB CLI.
- [ ] Project Initialization.
- [ ] Build System.
- [ ] VS Code Extension.
- [ ] Syntax Highlighting.
- [ ] Language Server.
- [ ] Debugging Tools.

### Phase 5 — Ecosystem

- [ ] KZA Standard Library.
- [ ] KZA Packages.
- [ ] Package Registry.
- [ ] Documentation Website.
- [ ] Community Contributions.
- [ ] macOS Distribution.
- [ ] Windows Distribution.
- [ ] Linux Distribution.

# 11. Long-term Vision

Наша долгосрочная цель — создать самостоятельную технологическую платформу, которая позволит разработчикам создавать современные приложения с помощью KZA.

Мы стремимся к тому, чтобы KZA стал полноценным инструментом разработки, имеющим собственный компилятор, runtime, стандартную библиотеку, пакетный менеджер и сообщество.

Мы верим, что языки программирования могут развиваться благодаря инициативам разработчиков из любой страны.

**KZA — это вклад KZ Beta в будущее открытых технологий и развитие казахского языка в программировании.**

---

# 12. Project Identity

**KZA Language**

*Code beyond language barriers.*

Created with ambition by **KZ Beta**.

GitHub: `github.com/sadykbekAzamat/kza`

Website: To be announced.

License: MIT (planned).

**Built for developers. Open for everyone.**