//! The string table is data, so it gets tests like data: no gaps, no surprises.

use bookself_app::i18n::{Key, Lang, REPORT_KINDS};
use bookself_app::preview;
use bookself_core::models::LedgerBalance;
use bookself_core::reports::TrialBalance;

#[test]
fn every_key_has_text() {
    for key in Key::ALL {
        let text = Lang::En.t(*key);
        assert!(
            !text.trim().is_empty(),
            "key {key:?} has no text for English"
        );
    }
}

#[test]
fn labels_stay_ascii_for_windows_consoles() {
    for key in Key::ALL {
        let text = Lang::En.t(*key);
        assert!(
            text.is_ascii(),
            "key {key:?} needs a fallback: {text:?} is not ASCII"
        );
    }
}

#[test]
fn no_label_has_stray_whitespace() {
    for key in Key::ALL {
        let text = Lang::En.t(*key);
        assert_eq!(text.trim(), text, "key {key:?} has padding");
        assert!(
            !text.contains("  "),
            "key {key:?} has a double space: {text:?}"
        );
    }
}

#[test]
fn every_report_kind_has_its_own_label() {
    let mut seen = Vec::new();
    for kind in REPORT_KINDS {
        let label = Lang::En.report(kind);
        assert_ne!(
            label,
            Lang::En.t(Key::ReportUnknown),
            "report kind {kind:?} has no label of its own"
        );
        assert!(
            !seen.contains(&label),
            "two reports share the label {label:?}"
        );
        seen.push(label);
    }
    assert_eq!(seen.len(), REPORT_KINDS.len());
}

#[test]
fn an_unknown_report_kind_falls_back_instead_of_leaking_an_id() {
    assert_eq!(
        Lang::En.report("not_a_report"),
        Lang::En.t(Key::ReportUnknown)
    );
}

#[test]
fn english_is_the_default() {
    assert_eq!(Lang::default(), Lang::En);
}

#[test]
fn the_trial_balance_preview_lines_up() {
    let tb = TrialBalance {
        rows: vec![LedgerBalance {
            ledger_id: 1,
            name: "Cash".to_string(),
            group_name: "Cash-in-Hand".to_string(),
            nature: "asset".to_string(),
            opening: 0,
            debits: 50_000_000,
            credits: 0,
        }],
        total_debit: 50_000_000,
        total_credit: 0,
    };

    let out = preview::trial_balance(Lang::En, &tb);
    let lines: Vec<&str> = out.lines().collect();

    assert_eq!(lines.len(), 3, "header + one ledger + total");
    assert!(lines[0].contains(Lang::En.t(Key::ColumnLedger)));
    assert!(lines[0].contains(Lang::En.t(Key::ColumnCredit)));
    assert!(lines[1].contains("Cash"));
    assert!(lines[1].contains("Cash-in-Hand"));
    assert!(lines[2].starts_with(Lang::En.t(Key::RowTotal)));
    for line in &lines {
        assert_eq!(*line, line.trim_end(), "no trailing padding: {line:?}");
    }
}

#[test]
fn the_heading_is_underlined_to_its_own_width() {
    let out = preview::heading("Trial balance", "Demo Traders");
    let lines: Vec<&str> = out.lines().collect();

    assert_eq!(lines[0], "Trial balance");
    assert_eq!(lines[1], "Demo Traders");
    assert_eq!(lines[2], "-".repeat(13), "the longer line wins");
}
