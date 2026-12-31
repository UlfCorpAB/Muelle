//! Simple sums typed into the search: `12*3`, `(4 + 5) / 2`, `200 + 10%`.

/// The answer to what was typed, written with the same sign for decimals; `None`
/// if it is no sum, or has no answer. `comma`: that sign is a comma here.
#[must_use]
pub fn answer(typed: &str, comma: bool) -> Option<String> {
    let parts = parts(typed, comma)?;
    let numbers = parts.iter().filter(|part| matches!(part, Part::Number(_)));
    let has_sign = |sign: &Part| matches!(sign, Part::Sign('+' | '-' | '*' | '/' | '^' | '%'));
    if numbers.count() == 0 || !parts.iter().skip(1).any(has_sign) || is_date(typed) {
        return None;
    }
    let mut sum = Sum { parts, at: 0 };
    let value = sum.plus()?;
    if sum.at != sum.parts.len() || !value.is_finite() {
        return None;
    }
    Some(written(value, comma))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    Number(f64),
    Sign(char),
}

/// `None` as soon as there is something that belongs to no sum.
fn parts(typed: &str, comma: bool) -> Option<Vec<Part>> {
    // Longer ones are pasted text.
    const MOST: usize = 80;
    let signs: Vec<char> = typed.chars().take(MOST + 1).collect();
    if signs.len() > MOST {
        return None;
    }
    let mut parts = Vec::new();
    let mut at = 0;
    while let Some(&sign) = signs.get(at) {
        at += 1;
        let sign = match sign {
            ' ' | '\u{a0}' => continue,
            '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')' => sign,
            '−' | '–' => '-',
            '×' | 'x' | 'X' | '·' => '*',
            '÷' | ':' => '/',
            '0'..='9' | '.' | ',' => {
                let end = signs[at..]
                    .iter()
                    .position(|sign| !matches!(sign, '0'..='9' | '.' | ','))
                    .map_or(signs.len(), |more| at + more);
                parts.push(Part::Number(number(&signs[at - 1..end], comma)?));
                at = end;
                continue;
            }
            _ => return None,
        };
        parts.push(Part::Sign(sign));
    }
    Some(parts)
}

/// With thousands apart, or decimals: "1,250.5", or "1.250,5" where decimals
/// come after a comma. A point alone is always for decimals.
fn number(signs: &[char], comma: bool) -> Option<f64> {
    let text: String = signs.iter().collect();
    let count = |sign: char| text.matches(sign).count();
    let (points, commas) = (count('.'), count(','));
    let plain = match (points, commas) {
        (_, 0) => text,
        (0, 1) if comma || !by_three(&text, ',') => text.replace(',', "."),
        (0 | 1, _) if !comma => text.replace(',', ""),
        (_, 1) if comma => text.replace('.', "").replace(',', "."),
        _ => return None,
    };
    plain.parse().ok()
}

/// Whether what comes after the sign is three digits long: then it may well
/// be there to keep thousands apart.
fn by_three(text: &str, sign: char) -> bool {
    text.split_once(sign)
        .is_some_and(|(before, after)| !before.is_empty() && after.len() == 3)
}

/// "2026-12-31", "31/12/2026": three numbers with the same sign between them,
/// one of which can be a year.
fn is_date(typed: &str) -> bool {
    ['-', '/', '.'].iter().any(|sign| {
        let numbers: Vec<&str> = typed.trim().split(*sign).collect();
        let is_number = |part: &&str| {
            (1..=4).contains(&part.len()) && part.bytes().all(|digit| digit.is_ascii_digit())
        };
        let years = numbers.iter().filter(|part| part.len() == 4).count();
        numbers.len() == 3 && numbers.iter().all(is_number) && years == 1
    })
}

/// Without the noise at the end that comes of counting in twos.
fn written(value: f64, comma: bool) -> String {
    let large = value.abs() >= 1e15 || (value != 0.0 && value.abs() < 1e-6);
    let mut text = if large {
        format!("{value:e}")
    } else {
        let whole = value.abs().max(1.0).log10().floor() as usize;
        let decimals = 12_usize.saturating_sub(whole).min(10);
        let text = format!("{value:.decimals$}");
        match text.contains('.') {
            true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
            false => text,
        }
    };
    if text == "-0" {
        text = "0".into();
    }
    if comma { text.replace('.', ",") } else { text }
}

struct Sum {
    parts: Vec<Part>,
    at: usize,
}

impl Sum {
    fn next(&self) -> Option<char> {
        match self.parts.get(self.at) {
            Some(Part::Sign(sign)) => Some(*sign),
            _ => None,
        }
    }

    fn take(&mut self, sign: char) -> bool {
        let is = self.next() == Some(sign);
        self.at += usize::from(is);
        is
    }

    fn plus(&mut self) -> Option<f64> {
        let mut value = self.times()?.0;
        while let Some(sign @ ('+' | '-')) = self.next() {
            self.at += 1;
            let (more, percent) = self.times()?;
            // Of what is there already, as every calculator has it.
            let more = if percent { value * more } else { more };
            value += if sign == '+' { more } else { -more };
        }
        Some(value)
    }

    /// And whether it is nothing but a percentage.
    fn times(&mut self) -> Option<(f64, bool)> {
        let (mut value, mut percent) = self.signed()?;
        loop {
            match self.next() {
                Some('*') => {
                    self.at += 1;
                    value *= self.signed()?.0;
                }
                Some('/') => {
                    self.at += 1;
                    value /= self.signed()?.0;
                }
                // "2(3 + 4)"
                Some('(') => value *= self.signed()?.0,
                _ => return Some((value, percent)),
            }
            percent = false;
        }
    }

    fn signed(&mut self) -> Option<(f64, bool)> {
        if self.take('-') {
            let (value, percent) = self.signed()?;
            return Some((-value, percent));
        }
        if self.take('+') {
            return self.signed();
        }
        let base = self.one()?;
        let mut value = if self.take('^') {
            base.powf(self.signed()?.0)
        } else {
            base
        };
        let percent = self.take('%');
        if percent {
            value /= 100.0;
        }
        Some((value, percent))
    }

    fn one(&mut self) -> Option<f64> {
        if self.take('(') {
            let value = self.plus()?;
            // The last one may be left out.
            let is_closed = self.take(')') || self.at == self.parts.len();
            return is_closed.then_some(value);
        }
        let Some(Part::Number(value)) = self.parts.get(self.at) else {
            return None;
        };
        self.at += 1;
        Some(*value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_should_be_worked_out() {
        for (typed, is) in [
            ("12*3", "36"),
            ("12 x 3", "36"),
            ("2+3*4", "14"),
            ("(2+3)*4", "20"),
            ("(2+3)*(4", "20"),
            ("2(3+4)", "14"),
            ("10/4", "2.5"),
            ("10 ÷ 4", "2.5"),
            ("7 - 9", "-2"),
            ("-3 + 5", "2"),
            ("5--3", "8"),
            ("2^10", "1024"),
            ("-2^2", "-4"),
            ("0.1 + 0.2", "0.3"),
            ("1/3", "0.3333333333"),
            ("200 + 10%", "220"),
            ("200 - 25%", "150"),
            ("80*15%", "12"),
            ("50%", "0.5"),
            ("1,250 * 2", "2500"),
            ("1,5 * 2", "3"),
            ("1,250.5 * 2", "2501"),
            ("60000 * 60000", "3600000000"),
            ("0 * -1", "0"),
        ] {
            assert_eq!(answer(typed, false).as_deref(), Some(is), "{typed}");
        }
    }

    #[test]
    fn a_comma_should_be_for_decimals_where_it_is() {
        for (typed, is) in [
            ("1,5 * 3", "4,5"),
            ("1.5 * 3", "4,5"),
            ("1,250 * 2", "2,5"),
            ("1.250,5 * 2", "2501"),
        ] {
            assert_eq!(answer(typed, true).as_deref(), Some(is), "{typed}");
        }
    }

    #[test]
    fn what_is_no_sum_should_have_no_answer() {
        for typed in [
            "",
            "12",
            "-12",
            "()",
            "fl 21",
            "7 days to die",
            "2026-12-31",
            "31/12/2026",
            "31.12.2026",
            "12 *",
            "* 3",
            "1/0",
            "1.2.3 + 4",
            "+",
            "3 4",
            "5)",
            "x",
            "2x4 wood",
        ] {
            assert_eq!(answer(typed, false), None, "{typed}");
        }
        assert_eq!(answer(&"1+".repeat(100), false), None);
        // Four numbers, or none that is a year, are a sum.
        assert_eq!(answer("10-2-3", false).as_deref(), Some("5"));
        assert_eq!(answer("2026-12", false).as_deref(), Some("2014"));
    }
}
