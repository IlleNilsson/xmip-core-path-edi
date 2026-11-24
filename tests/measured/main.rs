//! The module's timing program (`doc/governance/rust-style.md` section
//! 5c): a path read held to the millisecond rule (`CONTRIBUTING.md`: over a
//! millisecond beyond load is a defect). A plain `cargo test` leaves it
//! out; the landing runs it after every other test of the module, alone,
//! one test at a time (`cargo test --test measured --all-features --
//! --test-threads=1`), so what is measured is Xmip's work and not its
//! neighbors':
//!
//! - a path cuts only its segment and walks the rest uncut: `UNH/2/1` of
//!   the order the root's `carried` program routes by its message type is
//!   read well within the millisecond; of the same order grown to twenty
//!   thousand segments it is load, in proportion to the interchange, and is
//!   held only to a third of the interchange read whole into the syntax's
//!   tree, measured in the same rounds, so a read that builds the tree is
//!   caught however loaded the machine.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use contract::fixture::stream;
use edifact::syntax::Interchange;
use path::{Content, Namespaces, PathLanguage};
use xcore::ScalarValue;
use xcore::latency::{Spread, spread};
use xmip_core_path_edi::EdiLanguage;

/// A hundred fives of Messages for each path.
const ROUNDS: usize = 100 * xcore::fastest::FIVE;

/// The order the root's `carried` program drops, with `lines` order lines.
fn order(lines: usize) -> String {
    let mut text = String::from(
        "UNB+UNOC:3+PARTY-A:ZZZ+SYSTEM-TEST:ZZZ+261111:0905+A1'\n\
         UNH+1+ORDERS:D:24A:UN'\nBGM+220+PO-1+9'\n",
    );
    for line in 1..=lines {
        write!(text, "LIN+{line}++4006381333931:SRS'\nQTY+21:{line}:PCE'\n").expect("held");
    }
    write!(text, "UNS+S'\nUNT+{}+1'\nUNZ+1+A1'\n", 2 * lines + 4).expect("held");
    text
}

/// `path` read from `text` as a node reads it, a Message at a time:
/// compiled once, each round a Stream and a `Content` of its own, so the
/// text is decoded and walked every round; and beside each read, the same
/// text decoded and read whole into the syntax's tree.
fn read(what: &str, path: &str, text: &str, expected: &str) -> (Spread, Spread) {
    let compiled = EdiLanguage
        .compile(path, &Namespaces::new())
        .expect("compiles");
    let (mut walked, mut whole) = (Vec::new(), Vec::new());
    for _ in 0..ROUNDS {
        let message = stream(text);
        let started = Instant::now();
        let found = compiled.read(&Content::of(&message)).expect("reads");
        walked.push(started.elapsed());
        assert_eq!(found, Some(ScalarValue::Text(expected.into())), "{what}");
        let message = stream(text);
        let started = Instant::now();
        let tree = Content::of(&message)
            .text()
            .map(|text| Interchange::parse(text).is_ok());
        whole.push(started.elapsed());
        assert_eq!(tree.ok(), Some(true), "{what}: read whole");
    }
    (
        spread(what, walked),
        spread(&format!("{what}, read whole into the tree"), whole),
    )
}

#[test]
fn a_path_cuts_only_its_segment_and_walks_the_rest_uncut() {
    let (carried, _) = read(
        "UNH/2/1 of the carried order",
        "UNH/2/1",
        &order(1),
        "ORDERS",
    );
    assert!(
        carried.fastest_of_five < Duration::from_millis(1),
        "UNH/2/1 of the carried order: {carried:?}"
    );
    let grown = order(10_000);
    let measured = [
        (
            "UNH/2/1 of an order of 20,006 segments",
            "UNH/2/1",
            "ORDERS",
        ),
        ("UNZ/2 of it", "UNZ/2", "A1"),
    ]
    .map(|(what, path, expected)| (what, read(what, path, &grown, expected)));
    for (what, (walked, whole)) in measured {
        assert!(
            walked.fastest_of_five * 3 < whole.fastest_of_five,
            "{what}: {walked:?} walked, {whole:?} read whole"
        );
    }
}
