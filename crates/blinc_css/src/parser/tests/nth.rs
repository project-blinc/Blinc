//! An+B in `:nth-child` and the other `:nth-*` selectors.

use crate::parser::*;

/// The structural pseudo-class on the subject of the only rule of `css`.
fn structural(css: &str) -> StructuralPseudo {
    let result = Stylesheet::parse_with_errors(css);
    assert!(result.errors.is_empty(), "{css}: {:?}", result.errors);
    let (selector, _) = result.stylesheet.complex_rules().first().expect("a rule");
    selector
        .target()
        .expect("a subject")
        .parts
        .iter()
        .find_map(|part| match part {
            SelectorPart::PseudoClass(pseudo) => Some(pseudo.clone()),
            _ => None,
        })
        .expect("a structural pseudo-class")
}

#[test]
fn nth_child_takes_the_forms_of_an_plus_b() {
    let nth =
        |argument: &str| match structural(&format!(".x:nth-child({argument}) {{ opacity: 1; }}")) {
            StructuralPseudo::NthChild(nth) => (nth.a, nth.b),
            other => panic!("{other:?}"),
        };
    assert_eq!(nth("3"), (0, 3));
    assert_eq!(nth("+3"), (0, 3));
    assert_eq!(nth("-3"), (0, -3));
    assert_eq!(nth("even"), (2, 0));
    assert_eq!(nth("ODD"), (2, 1));
    assert_eq!(nth("n"), (1, 0));
    assert_eq!(nth("+n"), (1, 0));
    assert_eq!(nth("-n"), (-1, 0));
    assert_eq!(nth("2n"), (2, 0));
    assert_eq!(nth("2n+1"), (2, 1));
    assert_eq!(nth("2n-1"), (2, -1));
    assert_eq!(nth("-n+3"), (-1, 3));
    assert_eq!(nth("  3n  +  2 "), (3, 2));
    assert_eq!(nth("n - 4"), (1, -4));
}

#[test]
fn nth_last_child_and_the_of_type_forms_take_an_plus_b() {
    assert!(matches!(
        structural(".x:nth-last-child(2n+1) { opacity: 1; }"),
        StructuralPseudo::NthLastChild(nth) if (nth.a, nth.b) == (2, 1)
    ));
    assert!(matches!(
        structural(".x:nth-of-type(even) { opacity: 1; }"),
        StructuralPseudo::NthOfType(nth) if (nth.a, nth.b) == (2, 0)
    ));
    assert!(matches!(
        structural(".x:nth-last-of-type(-n+2) { opacity: 1; }"),
        StructuralPseudo::NthLastOfType(nth) if (nth.a, nth.b) == (-1, 2)
    ));
}

#[test]
fn an_nth_argument_that_is_not_an_plus_b_skips_the_rule() {
    for argument in ["", "foo", "2n+", "2 n", "n+n", "1.5", "2n+1 of .y"] {
        let css = format!(".x:nth-child({argument}) {{ opacity: 1; }}");
        let result = Stylesheet::parse_with_errors(&css);
        assert!(
            result.stylesheet.complex_rules().is_empty(),
            "`{argument}` parsed"
        );
        assert!(result.has_warnings(), "`{argument}` gave no diagnostic");
    }
}

#[test]
fn an_plus_b_counts_positions_from_one() {
    let matches = |a, b| -> Vec<usize> {
        let nth = Nth { a, b };
        (1..=8).filter(|&position| nth.matches(position)).collect()
    };
    assert_eq!(matches(2, 0), [2, 4, 6, 8]);
    assert_eq!(matches(2, 1), [1, 3, 5, 7]);
    assert_eq!(matches(0, 3), [3]);
    assert_eq!(matches(0, 0), Vec::<usize>::new());
    assert_eq!(matches(0, -2), Vec::<usize>::new());
    assert_eq!(matches(1, 0), [1, 2, 3, 4, 5, 6, 7, 8]);
    assert_eq!(matches(-1, 3), [1, 2, 3]);
    assert_eq!(matches(3, -1), [2, 5, 8]);
    assert_eq!(matches(-2, 8), [2, 4, 6, 8]);
}
