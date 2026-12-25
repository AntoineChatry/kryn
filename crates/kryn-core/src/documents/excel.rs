//! Sheets of a workbook, one line per row.

use std::fmt::Write as _;
use std::io::Cursor;

use calamine::{Data, Reader as _, SheetVisible};

use super::Refusal::*;
use super::{Text, MAX_TEXT};

pub fn read(bytes: Vec<u8>) -> Text {
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(|e| match e {
        calamine::Error::Xls(calamine::XlsError::Password) => Locked,
        _ => Unreadable,
    })?;
    let mut out = String::new();
    let mut any = false;
    for sheet in book.sheets_metadata().to_vec() {
        let hidden = if sheet.visible == SheetVisible::Visible { "" } else { ", hidden" };
        let Ok(cells) = book.worksheet_range(&sheet.name) else {
            let _ = writeln!(out, "\n[Sheet “{}”{hidden}: it could not be read.]", sheet.name);
            continue;
        };
        // Written by a program, a workbook has no results until Excel opens it.
        let formulas = book.worksheet_formula(&sheet.name).unwrap_or_default();
        let (row, column_) = formulas.start().unwrap_or_default();
        let missing = formulas
            .used_cells()
            .filter(|(r, c, f)| !f.is_empty() && cells.get_value((row + *r as u32, column_ + *c as u32)).is_none_or(|v| *v == Data::Empty))
            .count();
        if missing > 0 {
            let _ = writeln!(out, "\n[Sheet “{}”: {missing} formulas have no result in the file, their cells are empty here.]", sheet.name);
        }
        // Empty, or a sheet of charts.
        let Some((first_row, first_column)) = cells.start() else { continue };
        let _ = writeln!(out, "\n[Sheet “{}”{hidden}, from cell {}{}]", sheet.name, column(first_column), first_row + 1);
        any = true;
        for row in cells.rows() {
            let line: Vec<String> = row.iter().map(cell).collect();
            out.push_str(line.join("\t").trim_end());
            out.push('\n');
            if out.len() > MAX_TEXT {
                return Err(TooLong);
            }
        }
    }
    if any { Ok(out) } else { Err(NoText) }
}

/// 0 is A, 26 is AA.
pub(super) fn column(mut n: u32) -> String {
    let mut name = vec![];
    loop {
        name.insert(0, b'A' + (n % 26) as u8);
        if n < 26 {
            return String::from_utf8_lossy(&name).into_owned();
        }
        n = n / 26 - 1;
    }
}

fn cell(value: &Data) -> String {
    match value {
        Data::DateTime(d) if d.is_duration() => {
            let seconds = (d.as_f64() * 86_400.0).round() as i64;
            let sign = if seconds < 0 { "-" } else { "" };
            let s = seconds.abs();
            format!("{sign}{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        }
        Data::DateTime(d) => {
            let (year, month, day, h, m, s, _) = d.to_ymd_hms_milli();
            let time = format!("{h:02}:{m:02}:{s:02}");
            match (d.as_f64(), (h, m, s)) {
                (v, _) if (0.0..1.0).contains(&v) => time,
                (_, (0, 0, 0)) => format!("{year}-{month:02}-{day:02}"),
                _ => format!("{year}-{month:02}-{day:02} {time}"),
            }
        }
        // One line per row, one tab per column.
        v => v.to_string().trim().replace(['\t', '\n', '\r'], " "),
    }
}
