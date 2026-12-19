//! Runtime localization for the native UI.
//!
//! Keys are the original Russian UI strings. Locale files are embedded TSV
//! tables (`locales/en.tsv`, `de.tsv`, `fr.tsv`, `ar.tsv`) loaded once on first
//! use. Russian is the source language and needs no table. Arabic translations
//! are converted offline-by-runtime into visual order with Arabic contextual
//! presentation forms because egui's text engine shapes glyphs but has no bidi
//! reordering yet.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};
use tokload_core::Language;

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_language(lang: Language) {
    CURRENT.store(lang as u8, Ordering::SeqCst);
}

pub fn language() -> Language {
    match CURRENT.load(Ordering::SeqCst) {
        1 => Language::En,
        2 => Language::De,
        3 => Language::Fr,
        4 => Language::Ar,
        _ => Language::Ru,
    }
}

pub fn is_rtl() -> bool {
    language().is_rtl()
}

struct Tables {
    en: HashMap<&'static str, &'static str>,
    de: HashMap<&'static str, &'static str>,
    fr: HashMap<&'static str, &'static str>,
    ar: HashMap<&'static str, &'static str>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        en: parse_tsv(include_str!("../locales/en.tsv"), Language::En),
        de: parse_tsv(include_str!("../locales/de.tsv"), Language::De),
        fr: parse_tsv(include_str!("../locales/fr.tsv"), Language::Fr),
        ar: parse_tsv(include_str!("../locales/ar.tsv"), Language::Ar),
    })
}

/// Translate a UI key (the Russian source string) into the active language.
/// Falls back to the key itself (Russian) when a translation is missing.
pub fn t(key: &'static str) -> &'static str {
    let tables = tables();
    let map = match language() {
        Language::Ru => return key,
        Language::En => &tables.en,
        Language::De => &tables.de,
        Language::Fr => &tables.fr,
        Language::Ar => &tables.ar,
    };
    map.get(key).copied().unwrap_or(key)
}

/// Best-effort localization for user-facing text produced by the core engine
/// (warnings, validation errors, engine toasts). Unknown strings pass through
/// unchanged so technical details are never lost.
pub fn backend_text(text: &str) -> String {
    if matches!(language(), Language::Ru) {
        return text.to_string();
    }
    if let Some(name) = text.strip_prefix("Вход выполнен: @") {
        return format!("{} @{name}", t("Вход выполнен"));
    }
    if let Some(rest) = text.strip_prefix("Вход выполнен, но не удалось найти профиль @")
    {
        if let Some(name) = rest.strip_suffix(". Проверьте правильность ника и попробуйте снова.")
        {
            return t_seq(
                "Вход выполнен, но не удалось найти профиль @{}. Проверьте правильность ника и попробуйте снова.",
                &[name],
            );
        }
    }
    if let Some(value) = active_lookup(text) {
        return value.to_string();
    }
    text.to_string()
}

fn active_lookup(key: &str) -> Option<&'static str> {
    let tables = tables();
    let map = match language() {
        Language::Ru => return None,
        Language::En => &tables.en,
        Language::De => &tables.de,
        Language::Fr => &tables.fr,
        Language::Ar => &tables.ar,
    };
    map.get(key).copied()
}

/// Translate a template containing `{name}` placeholders and substitute args.
pub fn tf(key: &'static str, args: &[(&str, String)]) -> String {
    let mut out = t(key).to_string();
    for (name, value) in args {
        let needle = format!("{{{name}}}");
        if out.contains(&needle) {
            out = out.replace(&needle, value);
        }
    }
    out
}

/// Language-aware pluralized unit. `unit` identifies the dictionary prefix:
/// e.g. `video`, `file`, `subscription`, `stream`, `job`, `entry`, `minute`,
/// `hour`, `day`, `attempt`.
pub fn plural(n: i64, unit: &'static str) -> String {
    let form = plural_form(n);
    let key = format!("unit.{unit}.{form}");
    let translated = tables_lookup_key(key.as_str());
    if language() == Language::Ar {
        // Pre-shaped Arabic is laid out visually left-to-right: the counted
        // noun sits on the left and the number on its right, so an RTL reader
        // sees the number first.
        format!("{translated} {}", format_count_local(n))
    } else {
        format!("{} {}", format_count_local(n), translated)
    }
}

fn plural_form(n: i64) -> &'static str {
    let a = n.abs();
    match language() {
        Language::Ru => {
            if (11..=14).contains(&(a % 100)) {
                "many"
            } else {
                match a % 10 {
                    1 => "one",
                    2..=4 => "few",
                    _ => "many",
                }
            }
        }
        Language::Fr => {
            if a <= 1 {
                "one"
            } else {
                "many"
            }
        }
        _ => {
            if a == 1 {
                "one"
            } else {
                "many"
            }
        }
    }
}

fn format_count_local(n: i64) -> String {
    // Group thousands with a thin space (readable in all supported locales).
    let neg = n < 0;
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('\u{2009}');
        }
        out.push(ch);
    }
    if neg { format!("-{out}") } else { out }
}

/// Look up a dynamically built unit key (`unit.video.one`, ...) in the active
/// table. Falls back to the key itself only if a locale file lacks the unit.
fn tables_lookup_key(key: &str) -> &'static str {
    let tables = tables();
    let map = match language() {
        Language::Ru => return russian_unit(key),
        Language::En => &tables.en,
        Language::De => &tables.de,
        Language::Fr => &tables.fr,
        Language::Ar => &tables.ar,
    };
    if let Some(v) = map.get(key) {
        return v;
    }
    // TSV parser leaks keys, so look up via owned key fallback is not possible
    // without a static str. Unit keys are validated by tests; keep a safe default.
    russian_unit(key)
}

fn russian_unit(key: &str) -> &'static str {
    // Used for Russian and as a defensive fallback for unknown dynamic unit keys.
    const UNITS: &[(&str, &str)] = &[
        ("unit.video.one", "видео"),
        ("unit.video.few", "видео"),
        ("unit.video.many", "видео"),
        ("unit.file.one", "файл"),
        ("unit.file.few", "файла"),
        ("unit.file.many", "файлов"),
        ("unit.subscription.one", "подписка"),
        ("unit.subscription.few", "подписки"),
        ("unit.subscription.many", "подписок"),
        ("unit.stream.one", "поток"),
        ("unit.stream.few", "потока"),
        ("unit.stream.many", "потоков"),
        ("unit.job.one", "задание"),
        ("unit.job.few", "задания"),
        ("unit.job.many", "заданий"),
        ("unit.entry.one", "запись"),
        ("unit.entry.few", "записи"),
        ("unit.entry.many", "записей"),
        ("unit.minute.one", "минуту"),
        ("unit.minute.few", "минуты"),
        ("unit.minute.many", "минут"),
        ("unit.hour.one", "час"),
        ("unit.hour.few", "часа"),
        ("unit.hour.many", "часов"),
        ("unit.day.one", "день"),
        ("unit.day.few", "дня"),
        ("unit.day.many", "дней"),
        ("unit.attempt.one", "попытка"),
        ("unit.attempt.few", "попытки"),
        ("unit.attempt.many", "попыток"),
    ];
    UNITS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| *v)
        .unwrap_or("")
}

pub fn unit(key: &'static str) -> &'static str {
    let tables = tables();
    match language() {
        Language::Ru => {
            let ru = match key {
                "B" => "Б",
                "KB" => "КБ",
                "MB" => "МБ",
                "GB" => "ГБ",
                "TB" => "ТБ",
                "per_sec" => "/с",
                "just_now" => "только что",
                "ago" => "{time} назад",
                "no_date" => "—",
                _ => "",
            };
            if ru.is_empty() { key } else { ru }
        }
        _ => {
            let table_key = match key {
                "B" => "unit.B",
                "KB" => "unit.KB",
                "MB" => "unit.MB",
                "GB" => "unit.GB",
                "TB" => "unit.TB",
                "per_sec" => "unit.per_sec",
                other => other,
            };
            let map = match language() {
                Language::En => &tables.en,
                Language::De => &tables.de,
                Language::Fr => &tables.fr,
                Language::Ar => &tables.ar,
                Language::Ru => unreachable!(),
            };
            map.get(table_key).copied().unwrap_or(key)
        }
    }
}

fn parse_tsv(text: &'static str, lang: Language) -> HashMap<&'static str, &'static str> {
    let mut map = HashMap::new();
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('\t') else {
            continue;
        };
        let key = key.trim_end_matches('\r');
        let value = value.trim_end_matches('\r');
        let display: &'static str = if lang == Language::Ar {
            Box::leak(
                arabic_visual(&index_positional_placeholders(&unescape(value))).into_boxed_str(),
            )
        } else if value.contains('\\') {
            Box::leak(unescape(value).into_boxed_str())
        } else {
            value
        };
        map.insert(key, display);
    }
    map
}

fn unescape(s: &str) -> String {
    s.replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\\", "\\")
}

/// Replace sequential `{}` placeholders with invisible indexed markers before
/// Arabic visual reordering. `t_seq` later substitutes each argument at its
/// original logical position, so multi-argument templates stay correct even
/// though Arabic runs are reversed on screen.
fn index_positional_placeholders(value: &str) -> String {
    if !value.contains("{}") {
        return value.to_string();
    }
    let mut out = String::with_capacity(value.len() + 16);
    let mut rest = value;
    let mut index = 0usize;
    while let Some(pos) = rest.find("{}") {
        out.push_str(&rest[..pos]);
        out.push('\u{E000}');
        out.push_str(&index.to_string());
        out.push('\u{E001}');
        index += 1;
        rest = &rest[pos + 2..];
    }
    out.push_str(rest);
    out
}

fn substitute_marker(out: &mut String, index: usize, value: &str) -> bool {
    let marker = format!("\u{E000}{index}\u{E001}");
    if out.contains(&marker) {
        *out = out.replace(&marker, value);
        true
    } else {
        false
    }
}

// ---------------------------------------------------------------------------
// Arabic shaping + visual ordering
// ---------------------------------------------------------------------------

struct ArForms {
    iso: char,
    fin: Option<char>,
    init: Option<char>,
    med: Option<char>,
}

impl ArForms {
    const fn dual(iso: char, fin: char, init: char, med: char) -> Self {
        Self {
            iso,
            fin: Some(fin),
            init: Some(init),
            med: Some(med),
        }
    }
    const fn right(iso: char, fin: char) -> Self {
        Self {
            iso,
            fin: Some(fin),
            init: None,
            med: None,
        }
    }
    const fn isolated(iso: char) -> Self {
        Self {
            iso,
            fin: None,
            init: None,
            med: None,
        }
    }
    fn accepts_prev(&self) -> bool {
        self.fin.is_some()
    }
    fn connects_next(&self) -> bool {
        self.init.is_some()
    }
}

fn ar_forms(c: char) -> Option<ArForms> {
    use ArForms as F;
    Some(match c {
        '\u{0621}' => F::isolated('\u{FE80}'),
        '\u{0622}' => F::right('\u{FE81}', '\u{FE82}'),
        '\u{0623}' => F::right('\u{FE83}', '\u{FE84}'),
        '\u{0624}' => F::right('\u{FE85}', '\u{FE86}'),
        '\u{0625}' => F::right('\u{FE87}', '\u{FE88}'),
        '\u{0626}' => F::dual('\u{FE89}', '\u{FE8A}', '\u{FE8B}', '\u{FE8C}'),
        '\u{0627}' => F::right('\u{FE8D}', '\u{FE8E}'),
        '\u{0628}' => F::dual('\u{FE8F}', '\u{FE90}', '\u{FE91}', '\u{FE92}'),
        '\u{0629}' => F::right('\u{FE93}', '\u{FE94}'),
        '\u{062A}' => F::dual('\u{FE95}', '\u{FE96}', '\u{FE97}', '\u{FE98}'),
        '\u{062B}' => F::dual('\u{FE99}', '\u{FE9A}', '\u{FE9B}', '\u{FE9C}'),
        '\u{062C}' => F::dual('\u{FE9D}', '\u{FE9E}', '\u{FE9F}', '\u{FEA0}'),
        '\u{062D}' => F::dual('\u{FEA1}', '\u{FEA2}', '\u{FEA3}', '\u{FEA4}'),
        '\u{062E}' => F::dual('\u{FEA5}', '\u{FEA6}', '\u{FEA7}', '\u{FEA8}'),
        '\u{062F}' => F::right('\u{FEA9}', '\u{FEAA}'),
        '\u{0630}' => F::right('\u{FEAB}', '\u{FEAC}'),
        '\u{0631}' => F::right('\u{FEAD}', '\u{FEAE}'),
        '\u{0632}' => F::right('\u{FEAF}', '\u{FEB0}'),
        '\u{0633}' => F::dual('\u{FEB1}', '\u{FEB2}', '\u{FEB3}', '\u{FEB4}'),
        '\u{0634}' => F::dual('\u{FEB5}', '\u{FEB6}', '\u{FEB7}', '\u{FEB8}'),
        '\u{0635}' => F::dual('\u{FEB9}', '\u{FEBA}', '\u{FEBB}', '\u{FEBC}'),
        '\u{0636}' => F::dual('\u{FEBD}', '\u{FEBE}', '\u{FEBF}', '\u{FEC0}'),
        '\u{0637}' => F::dual('\u{FEC1}', '\u{FEC2}', '\u{FEC3}', '\u{FEC4}'),
        '\u{0638}' => F::dual('\u{FEC5}', '\u{FEC6}', '\u{FEC7}', '\u{FEC8}'),
        '\u{0639}' => F::dual('\u{FEC9}', '\u{FECA}', '\u{FECB}', '\u{FECC}'),
        '\u{063A}' => F::dual('\u{FECD}', '\u{FECE}', '\u{FECF}', '\u{FED0}'),
        '\u{0641}' => F::dual('\u{FED1}', '\u{FED2}', '\u{FED3}', '\u{FED4}'),
        '\u{0642}' => F::dual('\u{FED5}', '\u{FED6}', '\u{FED7}', '\u{FED8}'),
        '\u{0643}' => F::dual('\u{FED9}', '\u{FEDA}', '\u{FEDB}', '\u{FEDC}'),
        '\u{0644}' => F::dual('\u{FEDD}', '\u{FEDE}', '\u{FEDF}', '\u{FEE0}'),
        '\u{0645}' => F::dual('\u{FEE1}', '\u{FEE2}', '\u{FEE3}', '\u{FEE4}'),
        '\u{0646}' => F::dual('\u{FEE5}', '\u{FEE6}', '\u{FEE7}', '\u{FEE8}'),
        '\u{0647}' => F::dual('\u{FEE9}', '\u{FEEA}', '\u{FEEB}', '\u{FEEC}'),
        '\u{0648}' => F::right('\u{FEED}', '\u{FEEE}'),
        '\u{0649}' => F::right('\u{FEEF}', '\u{FEF0}'),
        '\u{064A}' => F::dual('\u{FEF1}', '\u{FEF2}', '\u{FEF3}', '\u{FEF4}'),
        // Persian / Urdu additions.
        '\u{067E}' => F::dual('\u{FB56}', '\u{FB57}', '\u{FB58}', '\u{FB59}'),
        '\u{0686}' => F::dual('\u{FB7A}', '\u{FB7B}', '\u{FB7C}', '\u{FB7D}'),
        '\u{0698}' => F::right('\u{FB8A}', '\u{FB8B}'),
        '\u{06AF}' => F::dual('\u{FB92}', '\u{FB93}', '\u{FB94}', '\u{FB95}'),
        '\u{06A9}' => F::dual('\u{FB8E}', '\u{FB8F}', '\u{FB90}', '\u{FB91}'),
        '\u{06CC}' => F::dual('\u{FBFC}', '\u{FBFD}', '\u{FBFE}', '\u{FBFF}'),
        '\u{0679}' => F::dual('\u{FB66}', '\u{FB67}', '\u{FB68}', '\u{FB69}'),
        '\u{0688}' => F::right('\u{FB88}', '\u{FB89}'),
        '\u{0691}' => F::right('\u{FB8C}', '\u{FB8D}'),
        '\u{06BA}' => F::right('\u{FB9E}', '\u{FB9F}'),
        '\u{06D2}' => F::right('\u{FBAE}', '\u{FBAF}'),
        _ => return None,
    })
}

fn is_arabic(c: char) -> bool {
    matches!(c as u32, 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

fn is_haraka(c: char) -> bool {
    matches!(c as u32, 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06ED)
}

fn is_tatweel(c: char) -> bool {
    c == '\u{0640}'
}

fn joins_next(c: char) -> bool {
    is_tatweel(c) || ar_forms(c).map(|f| f.connects_next()).unwrap_or(false)
}

fn accepts_prev(c: char) -> bool {
    is_tatweel(c) || ar_forms(c).map(|f| f.accepts_prev()).unwrap_or(false)
}

fn lam_alef_ligature(chars: &[char], i: usize) -> Option<(char, bool, usize)> {
    if chars.get(i) != Some(&'\u{0644}') {
        return None;
    }
    let next = *chars.get(i + 1)?;
    let (iso, fin) = match next {
        '\u{0627}' => ('\u{FEFB}', '\u{FEFC}'),
        '\u{0622}' => ('\u{FEF9}', '\u{FEFA}'),
        '\u{0623}' => ('\u{FEF5}', '\u{FEF6}'),
        '\u{0625}' => ('\u{FEF7}', '\u{FEF8}'),
        _ => return None,
    };
    let prev_dual = i > 0 && joins_next(filter_marks(chars, i - 1));
    Some((if prev_dual { fin } else { iso }, true, 2))
}

fn filter_marks(chars: &[char], mut i: usize) -> char {
    loop {
        if let Some(&c) = chars.get(i) {
            if is_haraka(c) {
                if i == 0 {
                    return '\0';
                }
                i -= 1;
                continue;
            }
            return c;
        }
        return '\0';
    }
}

/// Shape a single Arabic token (logical order) into presentation forms, then
/// reverse it into visual order.
fn shape_token_visual(token: &str) -> String {
    let chars: Vec<char> = token.chars().filter(|c| !is_haraka(*c)).collect();
    let mut logical = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if let Some((lig, _used_lam, skip)) = lam_alef_ligature(&chars, i) {
            logical.push(lig);
            i += skip;
            continue;
        }
        if is_tatweel(c) {
            logical.push(c);
            i += 1;
            continue;
        }
        let Some(forms) = ar_forms(c) else {
            logical.push(c);
            i += 1;
            continue;
        };
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let next = chars.get(i + 1).copied();
        let join_prev = prev
            .map(|p| joins_next(p) && forms.accepts_prev())
            .unwrap_or(false);
        // Lam followed by alef was handled above; other next characters decide
        // whether the current letter takes an initial/medial form.
        let join_next = match next {
            Some(n) => forms.connects_next() && accepts_prev(n),
            None => false,
        };
        let out = if join_prev && join_next {
            forms.med.or(forms.fin).unwrap_or(forms.iso)
        } else if join_prev {
            forms.fin.unwrap_or(forms.iso)
        } else if join_next {
            forms.init.unwrap_or(forms.iso)
        } else {
            forms.iso
        };
        logical.push(out);
        i += 1;
    }
    logical.into_iter().rev().collect()
}

/// Convert a logical Arabic (possibly mixed with Latin/numbers) string into a
/// visual left-to-right string ready to be rendered by an LTR-only shaper.
pub fn arabic_visual(input: &str) -> String {
    // Split into directional runs: Arabic words form RTL runs (reshaped and
    // reversed as a phrase), while Latin words/numbers/punctuation keep their
    // internal left-to-right order (so "4K Tokkit", URLs and placeholders stay
    // intact). Visual run order is the reverse of logical run order.
    let tokens: Vec<&str> = input.split_whitespace().collect();
    let mut runs: Vec<(bool, Vec<String>)> = Vec::new();
    for token in tokens {
        let arabic = token.chars().any(is_arabic);
        match runs.last_mut() {
            Some((last_arabic, words)) if *last_arabic == arabic => {
                words.push(if arabic {
                    shape_token_visual(token)
                } else {
                    token.to_string()
                });
            }
            _ => {
                let word = if arabic {
                    shape_token_visual(token)
                } else {
                    token.to_string()
                };
                runs.push((arabic, vec![word]));
            }
        }
    }
    let mut visual: Vec<String> = Vec::new();
    for (arabic, mut words) in runs.into_iter().rev() {
        if arabic {
            words.reverse();
        }
        visual.extend(words);
    }
    visual.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys_of(text: &'static str) -> Vec<&'static str> {
        text.lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t').map(|(k, _)| k.trim_end_matches('\r')))
            .collect()
    }

    fn placeholders(s: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = s;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else { break };
            out.push(after[..close].split(':').next().unwrap_or("").to_string());
            rest = &after[close + 1..];
        }
        out.sort();
        out
    }

    #[test]
    fn locale_tables_cover_english_and_keep_placeholders() {
        let en = include_str!("../locales/en.tsv");
        let en_keys: HashMap<&str, &str> = en
            .lines()
            .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
            .filter_map(|l| {
                l.split_once('\t')
                    .map(|(k, v)| (k.trim_end_matches('\r'), v.trim_end_matches('\r')))
            })
            .collect();
        for (name, text) in [
            ("de", include_str!("../locales/de.tsv")),
            ("fr", include_str!("../locales/fr.tsv")),
            ("ar", include_str!("../locales/ar.tsv")),
        ] {
            let keys = keys_of(text);
            for k in &keys {
                assert!(
                    en_keys.contains_key(k),
                    "{name}: key not present in en.tsv: {k}"
                );
            }
            for (k, v) in en_keys.clone() {
                assert!(keys.contains(&k), "{name}.tsv is missing key: {k}");
                let tr_value = text
                    .lines()
                    .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
                    .filter_map(|l| l.split_once('\t'))
                    .find(|(kk, _)| kk.trim_end_matches('\r') == k)
                    .map(|(_, vv)| vv.trim_end_matches('\r'))
                    .unwrap();
                assert_eq!(
                    placeholders(v),
                    placeholders(tr_value),
                    "{name}: placeholder mismatch for key: {k}"
                );
            }
        }
        // Every dynamic unit key must exist in English at least.
        for unit in [
            "video",
            "file",
            "subscription",
            "stream",
            "job",
            "entry",
            "minute",
            "hour",
            "day",
            "attempt",
        ] {
            for form in ["one", "few", "many"] {
                let k = format!("unit.{unit}.{form}");
                assert!(
                    en_keys.contains_key(k.as_str()),
                    "missing plural unit key {k}"
                );
            }
        }
    }

    #[test]
    fn arabic_positional_placeholders_keep_logical_argument_order() {
        let indexed = index_positional_placeholders("عرض {} من {}");
        let mut visual = arabic_visual(&indexed);
        assert!(substitute_marker(&mut visual, 0, "3"));
        assert!(substitute_marker(&mut visual, 1, "10"));
        let words: Vec<&str> = visual.split_whitespace().collect();
        assert_eq!(words[0], "10");
        assert_eq!(words[2], "3");
        assert_eq!(words[3], shape_token_visual("عرض"));
        assert!(!visual.contains('{'));
    }

    #[test]
    fn arabic_shaping_joins_letters_and_orders_words() {
        // "سلام" (peace): seen-initial + lam-alef final ligature + meem isolated.
        let shaped = shape_token_visual("سلام");
        let chars: Vec<char> = shaped.chars().collect();
        assert_eq!(chars[0], '\u{FEE1}'); // meem isolated comes first visually
        assert!(chars.contains(&'\u{FEB3}')); // seen initial
        assert!(chars.contains(&'\u{FEFC}')); // lam-alef final ligature
        // Two-word phrase: logical first word appears last (rightmost) visually.
        let visual = arabic_visual("مرحبا بالعالم");
        let first_visual_word = visual.split(' ').next().unwrap();
        let shaped_second = shape_token_visual("بالعالم");
        assert_eq!(first_visual_word, shaped_second);
        // Latin words stay intact and move to the left of an RTL sentence.
        let mixed = arabic_visual("تسجيل الدخول إلى TikTok");
        assert!(mixed.starts_with("TikTok "));
        assert!(mixed.ends_with(&shape_token_visual("تسجيل")));
        // Multi-word Latin phrases inside an Arabic sentence keep their order.
        let phrase = arabic_visual("استيراد 4K Tokkit من الملف");
        assert!(phrase.contains("4K Tokkit"));
        assert!(phrase.starts_with(&shape_token_visual("الملف")));
        // Placeholders with punctuation keep their order too.
        let counts = arabic_visual("+{} اشتراك · +{} فيديو · {} ملف");
        let expected = format!(
            "{} · {{}} {} · +{{}} {} +{{}}",
            shape_token_visual("ملف"),
            shape_token_visual("فيديو"),
            shape_token_visual("اشتراك")
        );
        assert_eq!(counts, expected);
    }
}

/// Translate a template with positional `{}` placeholders and substitute values in order.
pub fn t_seq(key: &'static str, args: &[&str]) -> String {
    let mut out = t(key).to_string();
    for (index, value) in args.iter().enumerate() {
        if substitute_marker(&mut out, index, value) {
            continue;
        }
        if let Some(pos) = out.find("{}") {
            out.replace_range(pos..pos + 2, value);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Localized labels for core enums
// ---------------------------------------------------------------------------

pub fn kind_label(kind: tokload_core::SubscriptionKind) -> &'static str {
    use tokload_core::SubscriptionKind as K;
    t(match kind {
        K::User => "Аккаунт",
        K::Hashtag => "Хэштег",
        K::Sound => "Звук",
        K::Video => "Видео",
        K::Collection => "Подборка",
        K::Liked => "Понравившиеся",
        K::Favorites => "Сохранённые",
        K::Trending => "Тренды",
    })
}

pub fn job_kind(kind: tokload_core::JobKind) -> &'static str {
    use tokload_core::JobKind as J;
    t(match kind {
        J::Sync => "Обновление подписки",
        J::Download => "Загрузка",
        J::Watermark => "Удаление водяного знака",
        J::RefreshMeta => "Обновление метаданных",
    })
}

pub fn source_kind_label(kind: tokload_core::ImportSourceKind) -> &'static str {
    use tokload_core::ImportSourceKind as K;
    t(match kind {
        K::TokkitSqlite => "База 4K Tokkit (SQLite)",
        K::TokkitJson => "Экспорт подписок 4K Tokkit (JSON)",
        K::TokkitCsv => "Экспорт подписок 4K Tokkit (CSV)",
        K::TikLoadJson => "Подписки TikLoad (JSON)",
        K::TikLoadBackup => "Резервная копия TikLoad (SQLite)",
        K::Unknown => "Неизвестный формат",
    })
}

pub fn quality_label(q: tokload_core::Quality) -> &'static str {
    use tokload_core::Quality as Q;
    t(match q {
        Q::Best => "Максимальное",
        Q::P1080 => "1080p",
        Q::P720 => "720p",
        Q::P480 => "480p",
        Q::P360 => "360p",
    })
}

pub fn auto_update_label(mode: tokload_core::AutoUpdateMode) -> &'static str {
    use tokload_core::AutoUpdateMode as M;
    t(match mode {
        M::Disabled => "Выключено",
        M::Pinned => "Только закреплённые",
        M::All => "Все подписки",
    })
}
