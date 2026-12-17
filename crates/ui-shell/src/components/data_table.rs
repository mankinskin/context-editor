//! App-agnostic sortable [`DataTable`] widget with tabular numerals and row
//! truncation for both Web DOM and Native Blitz (`native-ui`).

use dioxus::prelude::*;

use crate::bridge::set_ui_pointer_dragging;

/// Horizontal cell alignment in [`DataTable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableAlign {
    Left,
    Center,
    Right,
}

impl TableAlign {
    fn css_class(self) -> &'static str {
        match self {
            Self::Left => "ui-data-table-align-left text-left",
            Self::Center => "ui-data-table-align-center text-center",
            Self::Right => "ui-data-table-align-right text-right",
        }
    }
}

/// Column definition for [`DataTable`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub id: String,
    pub label: String,
    pub align: TableAlign,
    pub sortable: bool,
}

/// Single cell value in a [`TableRow`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableCell {
    pub text: String,
    pub sort_value: Option<i64>,
    pub tone_class: Option<String>,
}

impl TableCell {
    /// Plain text cell sorted lexicographically.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            sort_value: None,
            tone_class: None,
        }
    }

    /// Numeric cell displaying `label` while sorting numerically by `val`.
    pub fn num(
        label: impl Into<String>,
        val: i64,
    ) -> Self {
        Self {
            text: label.into(),
            sort_value: Some(val),
            tone_class: None,
        }
    }

    /// Text cell with an extra tone/color CSS class.
    pub fn toned(
        text: impl Into<String>,
        tone_class: impl Into<String>,
    ) -> Self {
        Self {
            text: text.into(),
            sort_value: None,
            tone_class: Some(tone_class.into()),
        }
    }
}

/// Single row in [`DataTable`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub key: String,
    pub cells: Vec<TableCell>,
    pub selected: bool,
}

/// Sort `rows` in-place by `sort_col` (using `sort_value` when both cells
/// provide one, falling back to lexicographical `text` comparison).
pub fn sort_table_rows(
    rows: &mut [TableRow],
    sort_col: Option<usize>,
    sort_asc: bool,
) {
    let Some(col_idx) = sort_col else {
        return;
    };
    rows.sort_by(|a, b| {
        let a_cell = a.cells.get(col_idx);
        let b_cell = b.cells.get(col_idx);
        let ord = match (a_cell, b_cell) {
            (Some(ac), Some(bc)) => match (ac.sort_value, bc.sort_value) {
                (Some(av), Some(bv)) => av.cmp(&bv),
                _ => ac.text.cmp(&bc.text),
            },
            (Some(ac), None) => ac.text.as_str().cmp(""),
            (None, Some(bc)) => "".cmp(bc.text.as_str()),
            (None, None) => std::cmp::Ordering::Equal,
        };
        if sort_asc {
            ord
        } else {
            ord.reverse()
        }
    });
}

/// Sortable, tabular-numeral data table with bounded row rendering.
#[component]
pub fn DataTable(
    #[props(default)] id: Option<String>,
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    #[props(default = 24)] max_rows: usize,
    #[props(default)] empty_label: Option<String>,
    #[props(default)] on_row_click: Option<EventHandler<String>>,
) -> Element {
    let mut sort_state = use_signal(|| (None::<usize>, true));
    let (sort_col, sort_asc) = *sort_state.read();

    let total_rows = rows.len();
    let mut sorted_rows = rows;
    sort_table_rows(&mut sorted_rows, sort_col, sort_asc);
    let overflow_count = total_rows.saturating_sub(max_rows);
    let visible_rows: Vec<TableRow> = sorted_rows.into_iter().take(max_rows).collect();
    let empty_text = empty_label.unwrap_or_else(|| "No rows.".to_string());
    let has_row_click = on_row_click.is_some();

    rsx! {
        div {
            id: id.unwrap_or_default(),
            class: "ui-data-table w-full flex flex-col text-xs font-mono tabular-nums border border-slate-700/80 rounded bg-slate-950/80 overflow-hidden",
            div { class: "ui-data-table-head flex items-center gap-2 px-2 py-1 border-b border-slate-700/80 bg-slate-900/90 text-[11px] font-bold uppercase text-slate-300",
                for (col_idx, col) in columns.iter().enumerate() {
                    {
                        let align_cls = col.align.css_class();
                        let is_sorted = sort_col == Some(col_idx);
                        let indicator = if is_sorted {
                            if sort_asc { " ▲" } else { " ▼" }
                        } else {
                            ""
                        };
                        if col.sortable {
                            rsx! {
                                button {
                                    key: "{col.id}",
                                    class: "ui-data-table-cell ui-interactive flex-1 min-w-0 truncate {align_cls} hover:text-white",
                                    onpointerdown: move |_| set_ui_pointer_dragging(true),
                                    onclick: move |_| {
                                        let (cur_col, cur_asc) = *sort_state.read();
                                        if cur_col == Some(col_idx) {
                                            sort_state.set((Some(col_idx), !cur_asc));
                                        } else {
                                            sort_state.set((Some(col_idx), true));
                                        }
                                    },
                                    "{col.label}{indicator}"
                                }
                            }
                        } else {
                            rsx! {
                                span {
                                    key: "{col.id}",
                                    class: "ui-data-table-cell flex-1 min-w-0 truncate {align_cls}",
                                    "{col.label}"
                                }
                            }
                        }
                    }
                }
            }

            if visible_rows.is_empty() {
                div { class: "ui-data-table-empty px-2 py-2 text-slate-500 text-center",
                    "{empty_text}"
                }
            } else {
                for row in visible_rows {
                    {
                        let row_key = row.key.clone();
                        let row_cls = if row.selected {
                            "ui-data-table-row ui-data-table-row-selected flex items-center gap-2 px-2 py-1 border-b border-slate-800/80 bg-sky-900/40 text-sky-100"
                        } else if has_row_click {
                            "ui-data-table-row ui-interactive flex items-center gap-2 px-2 py-1 border-b border-slate-800/80 hover:bg-white/5 text-slate-200 cursor-pointer"
                        } else {
                            "ui-data-table-row flex items-center gap-2 px-2 py-1 border-b border-slate-800/80 text-slate-200"
                        };
                        rsx! {
                            div {
                                key: "{row.key}",
                                class: "{row_cls}",
                                onclick: move |_| {
                                    if let Some(cb) = on_row_click {
                                        cb.call(row_key.clone());
                                    }
                                },
                                for (col_idx, col) in columns.iter().enumerate() {
                                    {
                                        let align_cls = col.align.css_class();
                                        let cell = row.cells.get(col_idx);
                                        let text = cell.map(|c| c.text.as_str()).unwrap_or("");
                                        let tone = cell
                                            .and_then(|c| c.tone_class.as_deref())
                                            .unwrap_or("");
                                        rsx! {
                                            span {
                                                key: "{col.id}",
                                                class: "ui-data-table-cell flex-1 min-w-0 truncate {align_cls} {tone}",
                                                "{text}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            if overflow_count > 0 {
                div { class: "ui-data-table-footer px-2 py-1 text-[10px] text-slate-400 text-right bg-slate-900/60",
                    "+{overflow_count} more"
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(
        key: &str,
        name: &str,
        count_label: &str,
        count_val: i64,
    ) -> TableRow {
        TableRow {
            key: key.to_string(),
            cells: vec![
                TableCell::text(name),
                TableCell::num(count_label, count_val),
            ],
            selected: false,
        }
    }

    #[test]
    fn sort_table_rows_uses_numeric_sort_value_when_present() {
        let mut rows = vec![
            row("r1", "Wood", "20", 20),
            row("r2", "Stone", "100", 100),
            row("r3", "Iron", "3", 3),
        ];

        // Numeric ascending: 3 < 20 < 100 (lexicographical would be "100" < "20" < "3").
        sort_table_rows(&mut rows, Some(1), true);
        let keys_asc: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys_asc, vec!["r3", "r1", "r2"]);

        // Numeric descending: 100 > 20 > 3.
        sort_table_rows(&mut rows, Some(1), false);
        let keys_desc: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys_desc, vec!["r2", "r1", "r3"]);
    }

    #[test]
    fn sort_table_rows_falls_back_to_lexicographical_text_sort() {
        let mut rows = vec![
            row("r1", "Wood", "20", 20),
            row("r2", "Iron", "3", 3),
            row("r3", "Stone", "100", 100),
        ];

        sort_table_rows(&mut rows, Some(0), true);
        let keys_asc: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys_asc, vec!["r2", "r3", "r1"]);

        sort_table_rows(&mut rows, Some(0), false);
        let keys_desc: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys_desc, vec!["r1", "r3", "r2"]);
    }
}
