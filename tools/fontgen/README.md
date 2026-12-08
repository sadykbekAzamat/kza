# kza-fontgen

Makes `runtime/kza_font.bin`, the font KZA programs draw text with (`мәтін_сал`).

- **Source:** Noto Sans 2.015, Regular and Bold, © The Noto Project Authors, under the
  [SIL Open Font License 1.1](https://openfontlicense.org). The licence travels inside
  `kza_font.bin`; `kzrunb licenses` prints it.
- **Characters:** ASCII, Latin-1, Latin Extended-A (the Kazakh Latin alphabet), all of
  Cyrillic (every Kazakh letter: Ә Ғ Қ Ң Ө Ұ Ү Һ І) and common punctuation (– — « » „ “ … № ₸ €),
  about 600 in each face. A character outside them is drawn as a box.
- **Format:** described at the top of `src/main.rs`; read by `src/ui/font.rs` and
  `runtime/kza_font.c`.

`kza_font.bin` is committed, so building KZA does not need this tool. To make it again
(for example, for more characters):

```bash
sh tools/fontgen/fetch.sh
```

It downloads the fonts, checks their SHA-256 and runs the generator, which also checks that
every outline it writes (letters built from parts included) fills the box the font gives it.
