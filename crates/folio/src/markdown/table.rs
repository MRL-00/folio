use std::rc::Rc;

use csv::{ReaderBuilder, StringRecord};
use rune::{Cx, El, GrowthSpec, TextStyle, col, row, text};

use crate::shared::tokens::typography;
use crate::shared::{AppState, Tokens};

const ROW_HEIGHT: f32 = 32.0;

#[derive(Default)]
pub(super) struct Table {
    source: String,
    sheet: Rc<Sheet>,
}

#[derive(Default)]
struct Sheet {
    records: Vec<StringRecord>,
    widths: Vec<f32>,
    error: Option<String>,
}

impl Table {
    fn load(&mut self, source: &str) -> Rc<Sheet> {
        if self.source != source {
            self.source = source.to_owned();
            self.sheet = Rc::new(Sheet::parse(source));
        }
        self.sheet.clone()
    }
}

impl Sheet {
    fn parse(source: &str) -> Self {
        let mut sheet = Self::default();
        let reader = ReaderBuilder::new().has_headers(false).flexible(true).from_reader(source.as_bytes());
        for result in reader.into_records() {
            let record = match result {
                Ok(record) => record,
                Err(error) => return Self { error: Some(error.to_string()), ..Self::default() },
            };
            if record.len() > sheet.widths.len() {
                sheet.widths.resize(record.len(), 112.0);
            }
            for (width, value) in sheet.widths.iter_mut().zip(record.iter()) {
                let chars = value.chars().take(40).count();
                *width = width.max(24.0 + chars as f32 * 7.5);
            }
            sheet.records.push(record);
        }
        sheet
    }

    fn line(&self, index: usize, gutter: f32, t: Tokens) -> El {
        let header = index == 0;
        let mut line = row().w_full().h(ROW_HEIGHT).border_sides([0.0, 0.0, 1.0, 0.0], t.line);
        line = if header {
            line.sticky_top(0.0).fill(t.bg)
        } else if index.is_multiple_of(2) {
            line.fill(t.well).hover_fill(t.accent_soft)
        } else {
            line.hover_fill(t.accent_soft)
        };
        line = line.child(
            row()
                .w(gutter)
                .h_full()
                .items_center()
                .justify_end()
                .pr(12.0)
                .sticky_left(0.0)
                .fill(if header { t.bg } else { t.page })
                .border_sides([0.0, 1.0, 0.0, 0.0], t.line)
                .child(text(if header { "#".to_owned() } else { index.to_string() }).font(typography::MONO).color(t.muted)),
        );
        for (column, &width) in self.widths.iter().enumerate() {
            let value = self.records[index].get(column).unwrap_or_default();
            let label = if header && value.trim().is_empty() {
                text(format!("Column {}", column + 1)).color(t.muted)
            } else if value.contains(['\r', '\n']) {
                text(value.replace("\r\n", "\n").replace(['\r', '\n'], " ↵ ")).color(t.fg).help(value)
            } else {
                text(value.to_owned()).color(t.fg).help_when_truncated(value)
            };
            line = line.child(
                row()
                    .w(width)
                    .grow(1.0)
                    .h_full()
                    .px(12.0)
                    .items_center()
                    .border_sides([0.0, 1.0, 0.0, 0.0], t.line)
                    .child(label.font(if header { TextStyle::new(12.0, 600.0) } else { typography::BODY }).w_full().truncate()),
            );
        }
        line
    }
}

pub(super) fn view(s: &AppState, _cx: &mut Cx<AppState>, t: Tokens) -> El {
    let sheet = s.markdown.table.borrow_mut().load(&s.markdown.content);
    let page = col().key("csv-preview").w_full().h_full().min_h(0.0).px(12.0).pb(super::reserved_bottom(s));
    if sheet.records.is_empty() {
        let message = match &sheet.error {
            Some(error) => format!("Couldn’t read CSV: {error}"),
            None => "This CSV file is empty.".to_owned(),
        };
        return page.center().child(text(message).font(typography::BODY).color(t.muted));
    }

    let rows = sheet.records.len() - 1;
    let columns = sheet.widths.len();
    let gutter = (rows.to_string().len() as f32 * 7.0 + 24.0).max(46.0);
    let width = gutter + sheet.widths.iter().sum::<f32>();
    let grid = col()
        .key("csv-rows")
        .w_full()
        .min_w(width)
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows + 1,
            ROW_HEIGHT,
            |_: &AppState, i| format!("csv-row-{i}").into(),
            move |_: &AppState, i| sheet.line(i, gutter, t),
        )
        .virtual_rows_version(rows)
        .virtual_row_heights(|_: &AppState, _| ROW_HEIGHT)
        .virtual_row_heights_version(ROW_HEIGHT.to_bits())
        .virtual_sticky_headers([0]);
    let row_label = if rows == 1 { "row" } else { "rows" };
    let column_label = if columns == 1 { "column" } else { "columns" };
    page.child(
        col()
            .key("csv-scroll")
            .w_full()
            .h(0.0)
            .grow(1.0)
            .min_h(0.0)
            .fill(t.reading)
            .radius(8.0)
            .border(1.0, t.line)
            .scroll_xy()
            .child(grid),
    )
    .child(
        text(format!("{rows} {row_label}  ·  {columns} {column_label}"))
            .font(typography::SMALL)
            .color(t.muted)
            .pt(8.0)
            .pl(4.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_bom_quotes_and_multiline_records() {
        let sheet = Sheet::parse("\u{feff}Name,Notes\r\n\"Lee, Sam\",\"one\r\n\"\"two\"\"\"\r\n");
        assert_eq!(sheet.records.len(), 2);
        assert_eq!(&sheet.records[0][0], "Name");
        assert_eq!(&sheet.records[1][0], "Lee, Sam");
        assert_eq!(&sheet.records[1][1], "one\r\n\"two\"");
    }

    #[test]
    fn tracks_widest_record_and_reloads_same_length_edits() {
        let mut cache = Table::default();
        let source = "a,b\n1,2,3\n4\n";
        let sheet = cache.load(source);
        assert_eq!(sheet.widths.len(), 3);
        assert_eq!(sheet.records[2].len(), 1);
        assert!(Rc::ptr_eq(&sheet, &cache.load(source)));
        assert_eq!(&cache.load(&source.replace('3', "5")).records[1][2], "5");
        assert!(cache.load("").records.is_empty());
    }

    #[test]
    fn wide_table_scrolls_and_mounts_only_nearby_rows() {
        let size = (320.0, 280.0);
        let spec = rune::AppSpec::<AppState>::new("CSV", size, || AppState::default(), |s, cx| {
            view(s, cx, crate::shared::tokens(false))
        });
        let mut state = AppState::default();
        state.markdown.content = "a,b,c,d\n".to_owned() + &"1,2,3,4\n".repeat(5000);
        let mut rt = rune::App::new(spec).with_state(state).headless_runtime(size, rune::Env::new(false, 2.0));
        rt.frame(0.0);
        let (x, y) = rt.scroll_max_f64("csv-scroll").unwrap();
        assert!(x > 0.0 && y > 150_000.0);
        assert!(rt.find("csv-row-5000").is_none());
        rt.update(|_, tx| {
            tx.instant();
            tx.scroll_to_y("csv-scroll", y as f32);
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.find("csv-row-5000").is_some());
        assert!(rt.find("csv-row-0").is_some());
    }
}
