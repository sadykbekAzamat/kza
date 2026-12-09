/* The JSON tokenizer and quoting for the @json library: the same as json::tokens and
 * json::quote in src/json.rs, whose messages come before this file (KZA_MSG_JSON_*). Only
 * in programs that use them. */

static int kza_json_hex4(const char *s, int64_t len, int64_t at, uint32_t *out) {
    uint32_t v = 0;
    int64_t k;
    if (at < 0 || at + 4 > len) return 0;
    for (k = 0; k < 4; k++) {
        char d = s[at + k];
        uint32_t x;
        if (d >= '0' && d <= '9')
            x = (uint32_t)(d - '0');
        else if (d >= 'a' && d <= 'f')
            x = (uint32_t)(d - 'a' + 10);
        else if (d >= 'A' && d <= 'F')
            x = (uint32_t)(d - 'A' + 10);
        else
            return 0;
        v = v * 16 + x;
    }
    *out = v;
    return 1;
}

static void kza_json_utf8(kza_buf *b, uint32_t c) {
    char u[4];
    if (c < 0x80) {
        u[0] = (char)c;
        kza_buf_add_bytes(b, u, 1);
    } else if (c < 0x800) {
        u[0] = (char)(0xC0 | (c >> 6));
        u[1] = (char)(0x80 | (c & 0x3F));
        kza_buf_add_bytes(b, u, 2);
    } else if (c < 0x10000) {
        u[0] = (char)(0xE0 | (c >> 12));
        u[1] = (char)(0x80 | ((c >> 6) & 0x3F));
        u[2] = (char)(0x80 | (c & 0x3F));
        kza_buf_add_bytes(b, u, 3);
    } else {
        u[0] = (char)(0xF0 | (c >> 18));
        u[1] = (char)(0x80 | ((c >> 12) & 0x3F));
        u[2] = (char)(0x80 | ((c >> 6) & 0x3F));
        u[3] = (char)(0x80 | (c & 0x3F));
        kza_buf_add_bytes(b, u, 4);
    }
}

static void kza_json_place(kza_list *l, int64_t line, int64_t col) {
    char p[48];
    snprintf(p, sizeof p, "%lld:%lld", (long long)line, (long long)col);
    KZA_PUSH(l, kza_str, kza_str_copy(p, strlen(p)));
}

/* `JSON қатесі (жол:баған): <why><extra>` as a run-time error at (cline, ccol). */
static KZA_NORETURN void kza_json_fail(int64_t line, int64_t col, const char *why, const char *extra,
                                       int64_t extra_len, int cline, int ccol) {
    kza_buf b;
    char p[48];
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, KZA_MSG_JSON_ERROR);
    snprintf(p, sizeof p, "%lld:%lld): ", (long long)line, (long long)col);
    kza_buf_add_cstr(&b, p);
    kza_buf_add_cstr(&b, why);
    if (extra) kza_buf_add_bytes(&b, extra, (size_t)extra_len);
    kza_fail(KZA_TITLE_RUNTIME, kza_buf_finish(&b).ptr, cline, ccol);
}

/* json_bolshekter(matin) */
static kza_list *kza_json_tokens(kza_str text, int cline, int ccol) {
    static const char *const words[3] = {"true", "false", "null"};
    static const char *const short_words[3] = {"t", "f", "n"};
    const char *b = text.ptr;
    int64_t n = text.len, i = 0, line = 1, col = 1;
    kza_list *out = kza_list_new(sizeof(kza_str), 16);
    while (i < n) {
        char c = b[i];
        if (c == ' ' || c == '\t' || c == '\r') {
            i++;
            col++;
        } else if (c == '\n') {
            i++;
            line++;
            col = 1;
        } else if (c == '{' || c == '}' || c == '[' || c == ']' || c == ':' || c == ',') {
            KZA_PUSH(out, kza_str, kza_str_copy(b + i, 1));
            kza_json_place(out, line, col);
            i++;
            col++;
        } else if (c == '"') {
            int64_t start_line = line, start_col = col;
            kza_buf s;
            kza_buf_init(&s);
            kza_buf_add_cstr(&s, "\"");
            i++;
            col++;
            for (;;) {
                unsigned char d;
                if (i >= n) kza_json_fail(start_line, start_col, KZA_MSG_JSON_UNCLOSED, NULL, 0, cline, ccol);
                d = (unsigned char)b[i];
                if (d == '"') {
                    i++;
                    col++;
                    break;
                }
                if (d == '\\') {
                    char e, simple = 0;
                    uint32_t high, low, code;
                    int64_t used = 6;
                    if (i + 1 >= n) kza_json_fail(start_line, start_col, KZA_MSG_JSON_UNCLOSED, NULL, 0, cline, ccol);
                    e = b[i + 1];
                    switch (e) {
                    case '"': simple = '"'; break;
                    case '\\': simple = '\\'; break;
                    case '/': simple = '/'; break;
                    case 'b': simple = '\b'; break;
                    case 'f': simple = '\f'; break;
                    case 'n': simple = '\n'; break;
                    case 'r': simple = '\r'; break;
                    case 't': simple = '\t'; break;
                    }
                    if (simple) {
                        kza_buf_add_bytes(&s, &simple, 1);
                        i += 2;
                        col += 2;
                        continue;
                    }
                    if (e != 'u') {
                        char ch[5];
                        int64_t len = kza_utf8_len((unsigned char)e);
                        ch[0] = '\\';
                        memcpy(ch + 1, b + i + 1, (size_t)len);
                        kza_json_fail(line, col, KZA_MSG_JSON_BAD_ESCAPE, ch, len + 1, cline, ccol);
                    }
                    if (!kza_json_hex4(b, n, i + 2, &high))
                        kza_json_fail(line, col, KZA_MSG_JSON_BAD_UNICODE, NULL, 0, cline, ccol);
                    if (high >= 0xD800 && high < 0xDC00 && i + 7 < n && b[i + 6] == '\\' && b[i + 7] == 'u') {
                        if (kza_json_hex4(b, n, i + 8, &low) && low >= 0xDC00 && low < 0xE000) {
                            used = 12;
                            code = 0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00);
                        } else {
                            code = 0xFFFD;
                        }
                    } else if (high >= 0xD800 && high < 0xE000) {
                        code = 0xFFFD;
                    } else {
                        code = high;
                    }
                    kza_json_utf8(&s, code);
                    i += used;
                    col += used;
                } else if (d < 0x20) {
                    kza_json_fail(line, col, KZA_MSG_JSON_CONTROL, NULL, 0, cline, ccol);
                } else {
                    int64_t len = kza_utf8_len(d);
                    kza_buf_add_bytes(&s, b + i, (size_t)len);
                    i += len;
                    col++;
                }
            }
            KZA_PUSH(out, kza_str, kza_buf_finish(&s));
            kza_json_place(out, start_line, start_col);
        } else if (c == '-' || (c >= '0' && c <= '9')) {
            int64_t start = i;
            int ok = 0;
            kza_buf s;
            if (c == '-') i++;
            if (i < n && b[i] == '0') {
                i++;
                ok = 1;
            } else if (i < n && b[i] >= '1' && b[i] <= '9') {
                while (i < n && b[i] >= '0' && b[i] <= '9') i++;
                ok = 1;
            }
            if (ok && i < n && b[i] == '.') {
                int64_t from = ++i;
                while (i < n && b[i] >= '0' && b[i] <= '9') i++;
                ok = i > from;
            }
            if (ok && i < n && (b[i] == 'e' || b[i] == 'E')) {
                int64_t from;
                i++;
                if (i < n && (b[i] == '+' || b[i] == '-')) i++;
                from = i;
                while (i < n && b[i] >= '0' && b[i] <= '9') i++;
                ok = i > from;
            }
            if (!ok) kza_json_fail(line, col, KZA_MSG_JSON_BAD_NUMBER, NULL, 0, cline, ccol);
            kza_buf_init(&s);
            kza_buf_add_cstr(&s, "#");
            kza_buf_add_bytes(&s, b + start, (size_t)(i - start));
            KZA_PUSH(out, kza_str, kza_buf_finish(&s));
            kza_json_place(out, line, col);
            col += i - start;
        } else {
            int w, found = -1;
            for (w = 0; w < 3; w++) {
                int64_t len = (int64_t)strlen(words[w]);
                if (n - i >= len && memcmp(b + i, words[w], (size_t)len) == 0) {
                    found = w;
                    break;
                }
            }
            if (found < 0) {
                int64_t len = kza_utf8_len((unsigned char)c);
                kza_json_fail(line, col, KZA_MSG_JSON_UNEXPECTED, b + i, len, cline, ccol);
            }
            KZA_PUSH(out, kza_str, kza_cstr(short_words[found]));
            kza_json_place(out, line, col);
            i += (int64_t)strlen(words[found]);
            col += (int64_t)strlen(words[found]);
        }
    }
    KZA_PUSH(out, kza_str, kza_cstr("$"));
    kza_json_place(out, line, col);
    return out;
}

/* json_tyrnaqta(matin) */
static kza_str kza_json_quote(kza_str text) {
    kza_buf b;
    int64_t i;
    kza_buf_init(&b);
    kza_buf_add_cstr(&b, "\"");
    for (i = 0; i < text.len; i++) {
        unsigned char c = (unsigned char)text.ptr[i];
        char esc[8];
        switch (c) {
        case '"': kza_buf_add_cstr(&b, "\\\""); break;
        case '\\': kza_buf_add_cstr(&b, "\\\\"); break;
        case '\n': kza_buf_add_cstr(&b, "\\n"); break;
        case '\r': kza_buf_add_cstr(&b, "\\r"); break;
        case '\t': kza_buf_add_cstr(&b, "\\t"); break;
        case '\b': kza_buf_add_cstr(&b, "\\b"); break;
        case '\f': kza_buf_add_cstr(&b, "\\f"); break;
        default:
            if (c < 0x20) {
                snprintf(esc, sizeof esc, "\\u%04x", (unsigned)c);
                kza_buf_add_cstr(&b, esc);
            } else {
                kza_buf_add_bytes(&b, text.ptr + i, 1);
            }
        }
    }
    kza_buf_add_cstr(&b, "\"");
    return kza_buf_finish(&b);
}
