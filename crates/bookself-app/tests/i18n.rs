//! The string table is data, so it gets tests like data: no gaps, no surprises.

use bookself_app::i18n::{Key, Lang, REPORT_KINDS};
use bookself_app::preview;
use bookself_core::models::LedgerBalance;
use bookself_core::reports::TrialBalance;

#[test]
fn every_key_has_text() {
    for lang in Lang::ALL {
        for key in Key::ALL {
            let text = lang.t(*key);
            assert!(
                !text.trim().is_empty(),
                "key {key:?} has no text for {lang:?}"
            );
        }
    }
}

#[test]
fn english_labels_stay_ascii_for_windows_consoles() {
    for key in Key::ALL {
        let text = Lang::En.t(*key);
        assert!(
            text.is_ascii(),
            "key {key:?} needs a fallback: {text:?} is not ASCII"
        );
    }
}

#[test]
fn hindi_is_written_in_devanagari() {
    let mut devanagari = 0;
    for key in Key::ALL {
        let text = Lang::Hi.t(*key);
        if text
            .chars()
            .any(|ch| ('\u{0900}'..='\u{097f}').contains(&ch))
        {
            devanagari += 1;
        }
    }
    // A handful of entries are names and key labels that Hindi keeps in Latin letters --
    // GST, GSTIN, Bookself, F1 -- and everything else must be Devanagari, not English
    // left behind under a Hindi name.
    let total = Key::ALL.len();
    assert!(
        devanagari * 100 / total >= 90,
        "only {devanagari} of {total} Hindi strings are Devanagari"
    );
}

#[test]
fn marathi_is_written_in_devanagari_too() {
    let mut devanagari = 0;
    for key in Key::ALL {
        let text = Lang::Marathi.t(*key);
        if text
            .chars()
            .any(|ch| ('\u{0900}'..='\u{097f}').contains(&ch))
        {
            devanagari += 1;
        }
    }
    // The same handful of technical names stay in Latin letters. Everything else must be
    // Marathi, not Hindi copied across under a Marathi name.
    let total = Key::ALL.len();
    assert!(
        devanagari * 100 / total >= 90,
        "only {devanagari} of {total} Marathi strings are Devanagari"
    );
}

#[test]
fn gujarati_is_written_in_gujarati() {
    let mut gujarati = 0;
    for key in Key::ALL {
        let text = Lang::Gujarati.t(*key);
        if text
            .chars()
            .any(|ch| ('\u{0A80}'..='\u{0AFF}').contains(&ch))
        {
            gujarati += 1;
        }
    }
    // Its own script, not Devanagari and not Hindi copied across: the two are different
    // shapes and a machine needs a different font for each.
    let total = Key::ALL.len();
    assert!(
        gujarati * 100 / total >= 90,
        "only {gujarati} of {total} Gujarati strings are in the Gujarati script"
    );
}

#[test]
fn bengali_is_written_in_bengali() {
    let mut bengali = 0;
    for key in Key::ALL {
        let text = Lang::Bengali.t(*key);
        if text
            .chars()
            .any(|ch| ('\u{0980}'..='\u{09FF}').contains(&ch))
        {
            bengali += 1;
        }
    }
    // Bengali looks close to Devanagari to a reader who knows neither and nothing like it to a
    // machine: another block, another font, another set of shapes.
    let total = Key::ALL.len();
    assert!(
        bengali * 100 / total >= 90,
        "only {bengali} of {total} Bengali strings are in the Bengali script"
    );
}

#[test]
fn tamil_is_written_in_tamil() {
    let mut tamil = 0;
    for key in Key::ALL {
        let text = Lang::Tamil.t(*key);
        if text
            .chars()
            .any(|ch| ('\u{0B80}'..='\u{0BFF}').contains(&ch))
        {
            tamil += 1;
        }
    }
    // The first southern script in the window: no Devanagari beside it, its own block, its
    // own font, and not one letter of Gujarati or Bengali in it.
    let total = Key::ALL.len();
    assert!(
        tamil * 100 / total >= 90,
        "only {tamil} of {total} Tamil strings are in the Tamil script"
    );
}

#[test]
fn telugu_is_written_in_telugu() {
    let mut telugu = 0;
    for key in Key::ALL {
        let text = Lang::Telugu.t(*key);
        if text
            .chars()
            .any(|ch| ('\u{0C00}'..='\u{0C7F}').contains(&ch))
        {
            telugu += 1;
        }
    }
    // Its own block and its own shapes: a Tamil or Kannada font will not draw a word of it.
    let total = Key::ALL.len();
    assert!(
        telugu * 100 / total >= 90,
        "only {telugu} of {total} Telugu strings are in the Telugu script"
    );
}

#[test]
fn malayalam_is_written_in_malayalam() {
    let mut malayalam = 0;
    for key in Key::ALL {
        let text = Lang::Malayalam.t(*key);
        if text
            .chars()
            .any(|ch| ('\u{0D00}'..='\u{0D7F}').contains(&ch))
        {
            malayalam += 1;
        }
    }
    // Malayalam sits beside Tamil in Unicode and nowhere near it in shape: its own block, its
    // own font, and the longest words of any language in this window.
    let total = Key::ALL.len();
    assert!(
        malayalam * 100 / total >= 90,
        "only {malayalam} of {total} Malayalam strings are in the Malayalam script"
    );
}

#[test]
fn kannada_is_written_in_kannada() {
    let mut kannada = 0;
    for key in Key::ALL {
        let text = Lang::Kannada.t(*key);
        if text
            .chars()
            .any(|ch| ('\u{0C80}'..='\u{0CFF}').contains(&ch))
        {
            kannada += 1;
        }
    }
    // Kannada shares a Unicode neighbourhood with Telugu and none of its letters: the older
    // script of the two, and the one a shop in Bengaluru writes its boards in.
    let total = Key::ALL.len();
    assert!(
        kannada * 100 / total >= 90,
        "only {kannada} of {total} Kannada strings are in the Kannada script"
    );
}

#[test]
fn an_unknown_language_code_is_not_a_guess() {
    assert_eq!(Lang::from_code("en"), Some(Lang::En));
    assert_eq!(Lang::from_code("HI"), Some(Lang::Hi));
    assert_eq!(Lang::from_code(" hi "), Some(Lang::Hi));
    assert_eq!(Lang::from_code("MR"), Some(Lang::Marathi));
    assert_eq!(Lang::from_code("gu"), Some(Lang::Gujarati));
    assert_eq!(Lang::from_code("bn"), Some(Lang::Bengali));
    assert_eq!(Lang::from_code("ta"), Some(Lang::Tamil));
    assert_eq!(Lang::from_code("te"), Some(Lang::Telugu));
    assert_eq!(Lang::from_code("ml"), Some(Lang::Malayalam));
    assert_eq!(Lang::from_code("KN"), Some(Lang::Kannada));
    assert_eq!(Lang::from_code("fr"), None);
    assert_eq!(Lang::from_code(""), None);

    for lang in Lang::ALL {
        assert_eq!(Lang::from_code(lang.code()), Some(*lang));
        assert!(!lang.label().trim().is_empty());
        assert!(
            lang.label().is_ascii(),
            "the picker reads before a font is loaded"
        );
    }
    assert_eq!(Lang::default(), Lang::En);
}

#[test]
fn no_label_has_stray_whitespace() {
    for lang in Lang::ALL {
        for key in Key::ALL {
            let text = lang.t(*key);
            assert_eq!(text.trim(), text, "key {key:?} has padding in {lang:?}");
            assert!(
                !text.contains("  "),
                "key {key:?} has a double space in {lang:?}: {text:?}"
            );
        }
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
