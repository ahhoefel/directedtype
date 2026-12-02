use std::path::Path;

use directedtype::compiler::knuth_plass::{
    parse_bcp47_hyphen_lang, HyphensMode, LineBreakMode, OverflowWrapMode, ParagraphLayoutOptions,
};
use directedtype::compiler::text::{
    create_font_context, prepare_rich_text_for_shaping_with_options,
};
use directedtype::compiler::{CompiledDocument, FsResolver, Value, VerifyOptions};
use directedtype::component::ComponentRegistry;
use directedtype::parse;

fn compile_doc(src: &str) -> CompiledDocument {
    let doc = parse(src).expect("parse ok");
    let registry = ComponentRegistry::standard();
    CompiledDocument::compile_with_registry_and_options(
        &doc,
        800.0,
        600.0,
        96.0,
        Path::new("."),
        &FsResolver,
        &registry,
        &VerifyOptions::default(),
    )
    .expect("compile ok")
}

fn find_text_height(compiled: &CompiledDocument, idx: usize) -> f64 {
    compiled
        .layout()
        .nodes
        .iter()
        .filter(|n| n.name == "Text")
        .nth(idx)
        .expect("text node exists")
        .rect
        .height
}

#[test]
fn test_auto_hyphenation_greedy_and_optimal_insert_hyphens_and_strip_unneeded() {
    let mut font_cx = create_font_context();
    let sample = "Supercalifragilistic extraordinary internationalization";

    for mode in [LineBreakMode::Greedy, LineBreakMode::Optimal] {
        let opts_auto = ParagraphLayoutOptions {
            line_break: mode,
            hyphens: HyphensMode::Auto,
            overflow_wrap: OverflowWrapMode::AllowOverflow,
            lang: Some(hypher::Lang::English),
            ..Default::default()
        };
        let prep = prepare_rich_text_for_shaping_with_options(
            &mut font_cx,
            sample,
            16.0,
            400.0,
            Some("Arial"),
            false,
            false,
            0.0,
            Some(20.0),
            Some(120.0),
            Some("Left"),
            0.0,
            &[],
            &[],
            &opts_auto,
        )
        .expect("Hyphens.Auto prepares text");

        assert!(
            !prep.text.contains('\u{00AD}'),
            "No raw U+00AD soft hyphen should survive shaping in {:?}: {:?}",
            mode,
            prep.text
        );
        assert!(
            !prep.pdf_text.contains('\u{00AD}'),
            "No raw U+00AD soft hyphen should survive in pdf_text in {:?}",
            mode
        );
        assert!(
            prep.text.contains('-'),
            "Hyphens.Auto ({:?}) should hyphenate long words in 120px column, got: {:?}",
            mode,
            prep.text
        );
    }
}

#[test]
fn test_hyphens_none_suppresses_manual_soft_hyphens() {
    let mut font_cx = create_font_context();
    let with_shy = "extra\u{00AD}ordinary extra\u{00AD}ordinary";

    for mode in [LineBreakMode::Greedy, LineBreakMode::Optimal] {
        let opts_none = ParagraphLayoutOptions {
            line_break: mode,
            hyphens: HyphensMode::None,
            overflow_wrap: OverflowWrapMode::AllowOverflow,
            ..Default::default()
        };
        let prep_none = prepare_rich_text_for_shaping_with_options(
            &mut font_cx,
            with_shy,
            16.0,
            400.0,
            Some("Arial"),
            false,
            false,
            0.0,
            Some(20.0),
            Some(75.0),
            Some("Left"),
            0.0,
            &[],
            &[],
            &opts_none,
        )
        .expect("Hyphens.None strips manual soft hyphens");
        assert!(
            !prep_none.text.contains('\u{00AD}') && !prep_none.text.contains('-'),
            "Hyphens.None ({:?}) must suppress manual soft hyphens, got {:?}",
            mode,
            prep_none.text
        );

        let opts_manual = ParagraphLayoutOptions {
            line_break: mode,
            hyphens: HyphensMode::Manual,
            overflow_wrap: OverflowWrapMode::AllowOverflow,
            ..Default::default()
        };
        let prep_manual = prepare_rich_text_for_shaping_with_options(
            &mut font_cx,
            with_shy,
            16.0,
            400.0,
            Some("Arial"),
            false,
            false,
            0.0,
            Some(20.0),
            Some(75.0),
            Some("Left"),
            0.0,
            &[],
            &[],
            &opts_manual,
        )
        .expect("Hyphens.Manual resolves manual soft hyphens");
        assert!(
            prep_manual.text.contains('-'),
            "Hyphens.Manual ({:?}) should break at manual soft hyphen, got {:?}",
            mode,
            prep_manual.text
        );
    }
}

#[test]
fn test_manual_soft_hyphen_overrides_auto_hyphenation_per_word() {
    let mut font_cx = create_font_context();

    // 1. Word with explicit manual `\-` only breaks at the manual point, not auto points
    let custom_word = "See in\u{00AD}ternationalization here";
    for mode in [LineBreakMode::Greedy, LineBreakMode::Optimal] {
        let opts = ParagraphLayoutOptions {
            line_break: mode,
            hyphens: HyphensMode::Auto,
            overflow_wrap: OverflowWrapMode::AllowOverflow,
            lang: Some(hypher::Lang::English),
            ..Default::default()
        };
        let prep = prepare_rich_text_for_shaping_with_options(
            &mut font_cx,
            custom_word,
            16.0,
            400.0,
            Some("Arial"),
            false,
            false,
            0.0,
            Some(20.0),
            Some(110.0),
            Some("Left"),
            0.0,
            &[],
            &[],
            &opts,
        )
        .expect("prep ok");

        // Any hyphen inside "internationalization" MUST be right after "in" (manual), never at auto positions
        let normalized = prep.text.replace('\u{2060}', "");
        for bad in ["inter-", "terna-", "nation-", "aliza-", "tion-"] {
            assert!(
                !normalized.contains(bad),
                "Manual soft hyphen must suppress auto break '{}' in {:?}, got: {:?}",
                bad,
                mode,
                normalized
            );
        }
        assert!(
            !normalized.contains('\u{00AD}'),
            "No raw U+00AD left in {:?}",
            normalized
        );
    }

    // 2. Leading `\-` on a word disables all hyphenation for that word while adjacent words still auto-hyphenate
    let suppressed = "\u{00AD}internationalization extraordinary";
    for mode in [LineBreakMode::Greedy, LineBreakMode::Optimal] {
        let opts = ParagraphLayoutOptions {
            line_break: mode,
            hyphens: HyphensMode::Auto,
            overflow_wrap: OverflowWrapMode::AllowOverflow,
            lang: Some(hypher::Lang::English),
            ..Default::default()
        };
        let prep = prepare_rich_text_for_shaping_with_options(
            &mut font_cx,
            suppressed,
            16.0,
            400.0,
            Some("Arial"),
            false,
            false,
            0.0,
            Some(20.0),
            Some(85.0),
            Some("Left"),
            0.0,
            &[],
            &[],
            &opts,
        )
        .expect("prep ok");
        let normalized = prep.text.replace('\u{2060}', "");
        assert!(
            normalized.contains("internationalization"),
            "Leading \\- must keep 'internationalization' unbroken under {:?}, got {:?}",
            mode,
            normalized
        );
        assert!(
            normalized.contains('-'),
            "Neighboring word 'extraordinary' should still auto-hyphenate under {:?}, got {:?}",
            mode,
            normalized
        );
    }
}

#[test]
fn test_env_lang_default_propagation_and_german_hyphenation() {
    let src = r#"
    \use {Paper} from "components/material/Paper.dt"
    \env font = \Font(family: "Arial", size: 14pt, line_height: 18pt);
    \env paragraph_style = \ParagraphStyle(hyphens: Hyphens.Auto, overflow_wrap: OverflowWrap.AllowOverflow);

    \Component GermanSection(x: Distance, y: Distance, width: Distance) {
        \env lang = "de-DE";
        \Paper(x: x, y: y, width: width, padding_x: 10px) {
            \Children
        }
    }

    // 0: default env lang == "en-US"
    \Text(x: 0px, y: 0px, width: 120px) {
        Internationalization
    }

    // 1: scoped \env lang = "de-DE" inside GermanSection propagates through Paper into Text
    \GermanSection(x: 0px, y: 100px, width: 140px) {
        \Text {
            Donaudampfschifffahrtsgesellschaft
        }
    }

    // 2: explicit lang override on Text
    \Text(x: 0px, y: 300px, width: 120px, lang: "xx-UNKNOWN") {
        Internationalization
    }
    "#;

    let compiled = compile_doc(src);
    let texts: Vec<_> = compiled
        .layout()
        .nodes
        .iter()
        .filter(|n| n.name == "Text")
        .collect();
    assert_eq!(texts.len(), 3);
    assert_eq!(
        texts[0].properties.get("lang"),
        Some(&Value::String("en-US".to_string()))
    );
    assert_eq!(
        texts[1].properties.get("lang"),
        Some(&Value::String("de-DE".to_string()))
    );
    assert_eq!(
        texts[2].properties.get("lang"),
        Some(&Value::String("xx-UNKNOWN".to_string()))
    );

    // German compound word wraps onto multiple lines under de-DE auto-hyphenation
    assert!(
        texts[1].rect.height > 30.0,
        "German compound word should auto-hyphenate across lines, height={}",
        texts[1].rect.height
    );
    // Unknown lang degrades cleanly to no auto-hyphenation (1 overflowing line under AllowOverflow)
    assert!(
        texts[2].rect.height < 30.0,
        "Unknown lang should not crash or auto-hyphenate, height={}",
        texts[2].rect.height
    );
    assert_eq!(parse_bcp47_hyphen_lang("de-DE"), Some(hypher::Lang::German));
    assert_eq!(parse_bcp47_hyphen_lang("en-US"), Some(hypher::Lang::English));
    assert_eq!(parse_bcp47_hyphen_lang("xx-UNKNOWN"), None);
}

#[test]
fn test_overflow_wrap_allow_overflow_vs_break_word_greedy_and_optimal() {
    // 1. Greedy & Optimal: truly indivisible token (no spaces, slashes, or hyphens) wraps under BreakWord,
    //    and stays 1 overflowing line under AllowOverflow
    let src = r#"
    \env font = \Font(family: "Arial", size: 12pt, line_height: 20px);

    // 0: Greedy + AllowOverflow -> 1 overflowing line (~12px)
    \Text(
        x: 0px, y: 0px, width: 100px,
        text: "abcdef0123456789abcdef0123456789abcdef0123456789",
        paragraph_style: \ParagraphStyle(line_break: LineBreak.Greedy, overflow_wrap: OverflowWrap.AllowOverflow)
    )

    // 1: Greedy + BreakWord -> multiple wrapped lines (> 40px)
    \Text(
        x: 0px, y: 100px, width: 100px,
        text: "abcdef0123456789abcdef0123456789abcdef0123456789",
        paragraph_style: \ParagraphStyle(line_break: LineBreak.Greedy, overflow_wrap: OverflowWrap.BreakWord)
    )

    // 2: Optimal + AllowOverflow -> 1 overflowing line (~12px)
    \Text(
        x: 0px, y: 250px, width: 100px,
        text: "abcdef0123456789abcdef0123456789abcdef0123456789",
        paragraph_style: \ParagraphStyle(line_break: LineBreak.Optimal, overflow_wrap: OverflowWrap.AllowOverflow)
    )

    // 3: Optimal + BreakWord -> multiple wrapped lines (> 40px)
    \Text(
        x: 0px, y: 350px, width: 100px,
        text: "abcdef0123456789abcdef0123456789abcdef0123456789",
        paragraph_style: \ParagraphStyle(line_break: LineBreak.Optimal, overflow_wrap: OverflowWrap.BreakWord)
    )
    "#;

    let compiled = compile_doc(src);
    let h_greedy_allow = find_text_height(&compiled, 0);
    let h_greedy_break = find_text_height(&compiled, 1);
    let h_opt_allow = find_text_height(&compiled, 2);
    let h_opt_break = find_text_height(&compiled, 3);

    assert!(
        h_greedy_break > h_greedy_allow + 20.0,
        "Greedy BreakWord ({h_greedy_break}) should wrap onto more lines than AllowOverflow ({h_greedy_allow})"
    );
    assert!(
        h_opt_break > h_opt_allow + 20.0,
        "Optimal BreakWord ({h_opt_break}) should wrap onto more lines than AllowOverflow ({h_opt_allow})"
    );
}

#[test]
fn test_optimal_break_word_starts_overlong_url_on_line_one_when_fewer_lines() {
    // In a 150px column, "See " (~30px) + a ~190px URL (~1.27x column width) needs 1 emergency break:
    // - Pushing URL to line 2 takes 3 lines ("See" / first 150px / remaining 40px)
    // - Starting URL on line 1 takes 2 lines ("See " + ~115px / remaining ~75px) with the SAME 1 break!
    let mut font_cx = create_font_context();
    let text = "See https://example.com/path/abcde12345";
    let opts = ParagraphLayoutOptions {
        line_break: LineBreakMode::Optimal,
        hyphens: HyphensMode::Auto,
        overflow_wrap: OverflowWrapMode::BreakWord,
        lang: Some(hypher::Lang::English),
        ..Default::default()
    };
    let prep = prepare_rich_text_for_shaping_with_options(
        &mut font_cx,
        text,
        14.0,
        400.0,
        Some("Arial"),
        false,
        false,
        0.0,
        Some(18.0),
        Some(150.0),
        Some("Left"),
        0.0,
        &[],
        &[],
        &opts,
    )
    .expect("Optimal BreakWord prep ok");

    let lines: Vec<&str> = prep.text.split('\n').collect();
    assert_eq!(
        lines.len(),
        2,
        "Optimal BreakWord should pack 'See <1.3x URL>' into 2 lines instead of leaving a 3-line stub, got: {:?}",
        lines
    );
    assert!(
        lines[0].starts_with("See https://"),
        "Line 1 should start the overlong URL inline to avoid an orphan 'See' stub, got: {:?}",
        lines
    );
    // URL should not have spurious auto-hyphens injected either
    assert!(
        !prep.text.contains('-'),
        "URLs should break without inserting hyphens, got: {:?}",
        prep.text
    );
}

#[test]
fn test_overflow_wrap_break_word_grapheme_cluster_safety() {
    // Combining marks (`e\u{0301}`) and multi-byte UTF-8 characters must never split mid-cluster
    let token = "cafe\u{0301}".repeat(6);
    let src = format!(
        r#"
    \env font = \Font(family: "Arial", size: 14pt, line_height: 20px);
    \Text(
        x: 0px, y: 0px, width: 60px,
        text: "{token}",
        paragraph_style: \ParagraphStyle(line_break: LineBreak.Optimal, overflow_wrap: OverflowWrap.BreakWord)
    )
    "#
    );
    let compiled = compile_doc(&src);
    let h = find_text_height(&compiled, 0);
    assert!(h >= 40.0, "Long combining-accent token should wrap cleanly, h={h}");
}

#[test]
fn test_unconstrained_text_with_letter_spacing_never_hyphenates_under_auto_default() {
    let src = r#"
    \env font = \Font(family: "Arial", size: 10pt, line_height: 14pt, letter_spacing: 0.35pt);
    \Text(x: 0px, y: 0px, text: "CHAPTER")
    \Text(x: 0px, y: 30px, text: "ADVICE FROM A CATERPILLAR")
    "#;
    let compiled = compile_doc(src);
    let texts: Vec<_> = compiled
        .layout()
        .nodes
        .iter()
        .filter(|n| n.name == "Text")
        .collect();
    assert_eq!(texts.len(), 2);
    for t in &texts {
        assert!(
            !t.formulas.has_constrained_width(),
            "Unconstrained Text must report has_constrained_width() == false"
        );
        assert!(
            t.rect.height < 20.0,
            "Unconstrained single-line Text must stay single-line under default Hyphens.Auto, h={}",
            t.rect.height
        );
    }
}
