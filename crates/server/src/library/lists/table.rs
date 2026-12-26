//! CSV: читаем терпимо, пишем так, чтобы таблица не приняла чужое название за формулу.

use std::collections::HashMap;

pub struct Table {
    head: HashMap<String, usize>,
    rows: Vec<Vec<String>>,
}
/// «Your Rating», «your_rating» и «YourRating» — один столбец.
fn key(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}
impl Table {
    pub fn read(text: &str) -> Self {
        let first = text.lines().next().unwrap_or("");
        // Пересохранённое в Excel бывает через точку с запятой
        let comma = if first.matches(';').count() > first.matches(',').count() { ';' } else { ',' };
        let mut rows = rows(text, comma).into_iter();
        let head = rows.next().unwrap_or_default().iter().enumerate().map(|(i, h)| (key(h), i)).collect();
        Self { head, rows: rows.collect() }
    }
    pub fn has(&self, name: &str) -> bool {
        self.head.contains_key(name)
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn lines(&self) -> impl Iterator<Item = Line<'_>> {
        self.rows.iter().map(|r| Line(&self.head, r))
    }
}
pub struct Line<'a>(&'a HashMap<String, usize>, &'a [String]);
impl Line<'_> {
    /// Непустая ячейка; название столбца — строчными буквами без пробелов.
    pub fn get(&self, name: &str) -> Option<String> {
        self.1.get(*self.0.get(name)?).map(|s| open(s).trim().to_string()).filter(|s| !s.is_empty())
    }
}

fn rows(text: &str, comma: char) -> Vec<Vec<String>> {
    let (mut all, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            c if quoted => cell.push(c),
            c if c == comma => row.push(std::mem::take(&mut cell)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                all.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        all.push(row);
    }
    all.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    all
}

/// Такую ячейку таблица сочла бы формулой. Уже стоящие впереди апострофы не в счёт: иначе своё от чужого не отличить.
fn formula(s: &str) -> bool {
    s.trim_start_matches('\'').starts_with(['=', '+', '-', '@', '\t', '\r'])
}
/// Обратно к тому, что было до `line`.
fn open(s: &str) -> &str {
    s.strip_prefix('\'').filter(|_| formula(s)).unwrap_or(s)
}
/// Строка файла с переводом строки.
pub fn line(cells: &[&str]) -> String {
    let cell = |s: &&str| {
        let safe = if formula(s) { format!("'{s}") } else { (*s).to_string() };
        if safe.contains([',', ';', '"', '\n', '\r']) { format!("\"{}\"", safe.replace('"', "\"\"")) } else { safe }
    };
    cells.iter().map(cell).collect::<Vec<_>>().join(",") + "\r\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_are_disarmed_and_come_back() {
        for s in ["=1+1", "+7", "-30-", "@home", "'=1", "''-x", "\tтаб", "Просто", "'Ведьма'", "Кавычки \"и\", запятая", "две\nстроки", ""]
        {
            let text = line(&["title", "n"]) + &line(&[s, "1"]);
            let safe = text.split("\r\n").nth(1).unwrap().trim_start_matches('"').to_string();
            assert!(!safe.starts_with(['=', '+', '-', '@', '\t']), "{s}: {safe}");
            let t = Table::read(&text);
            assert_eq!(t.lines().next().unwrap().get("title").unwrap_or_default(), s.trim(), "{s}");
        }
        // Чужой файл ничего не обезвреживал
        assert_eq!(Table::read("Name\n-30-").lines().next().unwrap().get("name").unwrap(), "-30-");
    }

    #[test]
    fn reads_what_is_left_of_a_broken_file() {
        let t = Table::read("Your Rating;Title\r\n8;\"Маяк; или \"\"Буй\"\"\"\r\n\r\n7;\"Оборван");
        let all: Vec<_> = t.lines().map(|l| (l.get("yourrating").unwrap(), l.get("title").unwrap())).collect();
        assert_eq!(all, [("8".into(), "Маяк; или \"Буй\"".into()), ("7".into(), "Оборван".into())]);
        assert_eq!(Table::read("").len(), 0);
    }
}
