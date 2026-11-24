#![forbid(unsafe_code)]

//! The edi path technology — a technology of `xmip-core-path`.
//!
//! [`EdiLanguage`] is the [`PathLanguage`] `edi`: a segment and an element
//! of an EDIFACT or X12 interchange, read for promote, route and process
//! and written for demote, in the contract technologies' own syntax
//! (`xmip-core-contract-edi-edifact` and `-edi-x12`); an X12 interchange is
//! told by its `ISA`.
//!
//! A path is `TAG[+QUALIFIER][#N]/ELEMENT[/COMPONENT]`, every number from 1:
//! `BGM/2` is the second element of the first `BGM`; `NAD+BY/2/1` the first
//! component of the second element of the `NAD` whose first element is
//! `BY`; `REF#2/2` the second element of the second `REF`.
//!
//! A read walks the Stream's own text a segment at a time — the
//! Foundation's one segment walk, `message::segment`, given the syntax's
//! delimiters by its contract technology — and cuts only a segment of its
//! tag into elements and components; past the one it points at it walks on
//! to the end, cutting nothing, so a malformed interchange is refused
//! wherever it is, in the walk's and the syntax's words. It never reads the
//! interchange into a tree. A write needs the whole
//! interchange: it replaces one component in the tree the syntax reads and
//! writes the interchange again in its own separators, a new Stream
//! (ADR-0013).

use contract::segment::Segment;
use contract::{ContractError, ValidationIssue};
use edifact::syntax::Interchange as Edifact;
use path::{CompiledExpression, Content, Editable, Namespaces, PathLanguage, Rewriting};
use x12::syntax::Interchange as X12;
use xcore::ScalarValue;

/// The language `edi`.
pub struct EdiLanguage;

impl PathLanguage for EdiLanguage {
    fn language(&self) -> &'static str {
        "edi"
    }

    fn compile(
        &self,
        expression: &str,
        namespaces: &Namespaces,
    ) -> Result<Box<dyn CompiledExpression>, ContractError> {
        namespaces.unused_by(self.language())?;
        Ok(Box::new(Address::parse(expression)?))
    }
}

/// Where a path points: the segment, which of them, and the component.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Address {
    tag: String,
    qualifier: Option<String>,
    occurrence: usize,
    element: usize,
    component: usize,
}

impl Address {
    fn parse(expression: &str) -> Result<Self, ContractError> {
        let refuse = || {
            ContractError::new(format!(
                "{expression:?} is not TAG[+QUALIFIER][#N]/ELEMENT[/COMPONENT], counted from 1"
            ))
        };
        let mut parts = expression.trim().split('/');
        let head = parts.next().ok_or_else(refuse)?;
        let number = |text: Option<&str>, default: usize| -> Result<usize, ContractError> {
            match text {
                None => Ok(default),
                Some(text) => text
                    .trim()
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(refuse),
            }
        };
        let element = number(Some(parts.next().ok_or_else(refuse)?), 0)?;
        let component = number(parts.next(), 1)?;
        if parts.next().is_some() {
            return Err(refuse());
        }
        let (head, occurrence) = match head.split_once('#') {
            Some((head, n)) => (head, number(Some(n), 1)?),
            None => (head, 1),
        };
        let (tag, qualifier) = match head.split_once('+') {
            Some((tag, qualifier)) => (tag, Some(qualifier.to_string())),
            None => (head, None),
        };
        let sound = (2..=3).contains(&tag.len())
            && tag
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        if !sound {
            return Err(refuse());
        }
        Ok(Self {
            tag: tag.to_string(),
            qualifier,
            occurrence,
            element,
            component,
        })
    }

    /// The segment this path points at among `walked`, cut, and where it
    /// lies, counted from 0: the `occurrence`th of those its tag and
    /// qualifier pick, `walked` taken no further than it.
    fn picked<L: Lies>(
        &self,
        walked: impl Iterator<Item = Result<L, ValidationIssue>>,
    ) -> Result<Option<(usize, Segment)>, ContractError> {
        let mut left = self.occurrence;
        for (at, lying) in walked.enumerate() {
            let lying = lying.map_err(refused)?;
            if lying.named() != self.tag {
                continue;
            }
            let segment = lying.cut();
            if self
                .qualifier
                .as_ref()
                .is_some_and(|qualifier| segment.simple(1) != qualifier)
            {
                continue;
            }
            left -= 1;
            if left == 0 {
                return Ok(Some((at, segment)));
            }
        }
        Ok(None)
    }

    /// The segment this path points at in `walk`, cut, and the rest walked
    /// to its end and cut no further, so a malformed interchange is refused
    /// wherever it is malformed.
    fn found<L: Lies>(
        &self,
        mut walk: impl Iterator<Item = Result<L, ValidationIssue>>,
    ) -> Result<Option<Segment>, ContractError> {
        let picked = self.picked(&mut walk)?;
        for lying in walk {
            lying.map_err(refused)?;
        }
        Ok(picked.map(|(_, segment)| segment))
    }
}

/// A segment as a walk meets it: its tag at once, cut into its elements
/// only when asked.
trait Lies {
    fn named(&self) -> &str;
    fn cut(&self) -> Segment;
}

impl Lies for edifact::segments::Lying<'_> {
    fn named(&self) -> &str {
        self.tag()
    }

    fn cut(&self) -> Segment {
        self.segment()
    }
}

impl Lies for x12::segments::Lying<'_> {
    fn named(&self) -> &str {
        self.tag()
    }

    fn cut(&self) -> Segment {
        self.segment()
    }
}

/// A segment of the tree a write edits.
impl Lies for &Segment {
    fn named(&self) -> &str {
        &self.tag
    }

    fn cut(&self) -> Segment {
        (*self).clone()
    }
}

/// Whether `text` is an X12 interchange, told by its `ISA`; else it is
/// EDIFACT.
fn x12(text: &str) -> bool {
    text.trim_start().starts_with("ISA")
}

/// The one refusal of a text that is not an interchange, in its syntax's
/// words.
fn refused(issue: ValidationIssue) -> ContractError {
    let ValidationIssue { message, .. } = issue;
    ContractError::new(format!("not an EDI interchange: {message}"))
}

/// An interchange, read whole into segments in its own syntax, for a write.
enum Interchange {
    Edifact(Edifact),
    X12(X12),
}

impl Interchange {
    fn read(text: &str) -> Result<Self, ContractError> {
        if x12(text) {
            X12::parse(text).map(Self::X12).map_err(refused)
        } else {
            Edifact::parse(text).map(Self::Edifact).map_err(refused)
        }
    }

    fn segments(&self) -> &[Segment] {
        match self {
            Self::Edifact(read) => read.segments(),
            Self::X12(read) => read.segments(),
        }
    }

    fn segments_mut(&mut self) -> &mut [Segment] {
        match self {
            Self::Edifact(read) => read.segments_mut(),
            Self::X12(read) => read.segments_mut(),
        }
    }

    fn written(&self) -> Result<String, ContractError> {
        match self {
            Self::Edifact(read) => read.written().map_err(ContractError::new),
            Self::X12(read) => read.written().map_err(ContractError::new),
        }
    }
}

impl Editable for Interchange {
    const MEDIA_TYPE: &'static str = "application/edifact";

    fn open(bytes: &[u8]) -> Result<Self, ContractError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|error| ContractError::new(format!("not UTF-8 text: {error}")))?;
        Self::read(text)
    }

    fn into_bytes(self) -> Result<Vec<u8>, ContractError> {
        self.written().map(String::into_bytes)
    }
}

impl CompiledExpression for Address {
    /// Walk the whole interchange, cutting only the segment it points at,
    /// never reading the interchange into a tree.
    fn read(&self, content: &Content<'_>) -> Result<Option<ScalarValue>, ContractError> {
        let text = content.text()?;
        let found = if x12(text) {
            self.found(X12::walk(text).map_err(refused)?)
        } else {
            self.found(Edifact::walk(text).map_err(refused)?)
        }?;
        Ok(found
            .and_then(|segment| {
                let element = segment.element(self.element);
                element.get(self.component - 1).cloned()
            })
            .map(ScalarValue::Text))
    }

    /// Replace one component. A segment the interchange does not hold is
    /// refused; an element or a component past the end is added, padded
    /// with empty ones, as a segment has no declared width to break.
    fn write(&self, rewriting: &mut Rewriting, value: ScalarValue) -> Result<(), ContractError> {
        let written = match value {
            ScalarValue::Null => String::new(),
            other => other
                .text()
                .ok_or_else(|| ContractError::new("binary has no text form in EDI"))?
                .into_owned(),
        };
        let interchange = rewriting.form_mut::<Interchange>()?;
        let (at, _) = self
            .picked(interchange.segments().iter().map(Ok))?
            .ok_or_else(|| ContractError::new(format!("the interchange holds no {}", self.tag)))?;
        let segment = &mut interchange.segments_mut()[at];
        if segment.elements.len() < self.element {
            segment.elements.resize(self.element, vec![String::new()]);
        }
        let element = &mut segment.elements[self.element - 1];
        if element.len() < self.component {
            element.resize(self.component, String::new());
        }
        element[self.component - 1] = written;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use contract::fixture::stream;
    use xcore::StreamId;

    const ORDERS: &str = "UNA:+.? 'UNB+UNOC:3+SENDER+RECEIVER+260907:1345+REF001'\
UNH+1+ORDERS:D:96A:UN'BGM+220+PO4711'DTM+137:20260907:102'NAD+BY+BUYER'\
NAD+SU+SUPPLIER'UNT+6+1'UNZ+1+REF001'";

    fn read(path: &str, text: &str) -> Option<ScalarValue> {
        let stream = stream(text);
        EdiLanguage
            .compile(path, &Namespaces::new())
            .expect("compiles")
            .read(&Content::of(&stream))
            .expect("reads")
    }

    fn text(value: &str) -> ScalarValue {
        ScalarValue::Text(value.into())
    }

    #[test]
    fn a_segment_element_and_component_are_read_by_tag_qualifier_and_occurrence() {
        assert_eq!(read("BGM/2", ORDERS), Some(text("PO4711")));
        assert_eq!(read("DTM/1/2", ORDERS), Some(text("20260907")));
        assert_eq!(read("NAD+SU/2", ORDERS), Some(text("SUPPLIER")));
        assert_eq!(read("NAD#2/2", ORDERS), Some(text("SUPPLIER")));
        assert_eq!(read("NAD+XX/2", ORDERS), None);
        assert_eq!(read("BGM/9", ORDERS), None);
        for wrong in ["bgm/2", "BGM", "BGM/0", "BGM/a", "BGM/1/2/3", "TOOLONG/1"] {
            assert!(
                EdiLanguage.compile(wrong, &Namespaces::new()).is_err(),
                "{wrong}"
            );
        }
    }

    const PURCHASE: &str = "ISA*00*          *00*          *ZZ*SENDER         *ZZ*RECEIVER       \
*260907*1345*U*00401*000000001*0*P*:~GS*PO*SENDER*RECEIVER*20260907*1345*1*X*004010~\
ST*850*0001~BEG*00*SA*PO4711**20260907~SE*3*0001~GE*1*1~IEA*1*000000001~";

    #[test]
    fn an_x12_interchange_is_told_by_its_isa_and_written_back_whole() {
        assert_eq!(read("ST/1", PURCHASE), Some(text("850")));
        assert_eq!(read("BEG/3", PURCHASE), Some(text("PO4711")));
        let mut rewriting = Rewriting::of(&stream(PURCHASE), StreamId::new(2));
        EdiLanguage
            .compile("BEG/3", &Namespaces::new())
            .and_then(|compiled| compiled.write(&mut rewriting, ScalarValue::Text("PO4712".into())))
            .expect("writes");
        let written = rewriting.finish().expect("finishes");
        assert_eq!(
            String::from_utf8_lossy(written.load().expect("held")),
            PURCHASE.replace("PO4711", "PO4712")
        );
        let mut rewriting = Rewriting::of(&stream(PURCHASE), StreamId::new(3));
        EdiLanguage
            .compile("BEG/3", &Namespaces::new())
            .and_then(|compiled| compiled.write(&mut rewriting, ScalarValue::Text("a*b".into())))
            .expect("held until written");
        assert!(
            rewriting.finish().is_err(),
            "a separator in a value is refused"
        );
    }

    #[test]
    fn a_component_is_rewritten_into_a_new_stream_released_as_it_must_be() {
        let mut rewriting = Rewriting::of(&stream(ORDERS), StreamId::new(2));
        let write = |path: &str, value: &str, rewriting: &mut Rewriting| {
            EdiLanguage
                .compile(path, &Namespaces::new())
                .and_then(|compiled| compiled.write(rewriting, ScalarValue::Text(value.into())))
        };
        write("BGM/2", "PO+1", &mut rewriting).expect("writes");
        write("NAD+BY/4/2", "late", &mut rewriting).expect("pads");
        assert!(write("QTY/1", "1", &mut rewriting).is_err());
        let written = rewriting.finish().expect("finishes");
        let text = String::from_utf8_lossy(written.load().expect("held"));
        assert!(text.contains("BGM+220+PO?+1'"), "{text}");
        assert!(text.contains("NAD+BY+BUYER++:late'"), "{text}");
        assert!(text.starts_with("UNA:+.? 'UNB"), "{text}");
    }

    /// Why `path` cannot be read from `text`.
    fn refusal(path: &str, text: &str) -> String {
        let stream = stream(text);
        EdiLanguage
            .compile(path, &Namespaces::new())
            .expect("compiles")
            .read(&Content::of(&stream))
            .expect_err("refused")
            .message
    }

    #[test]
    fn a_read_honors_the_release_and_the_service_characters_una_advises() {
        let released = "UNB+UNOC:3+S+R'FTX+AAI+++a?+b?'c?:d??e:f'UNZ+0+R'";
        assert_eq!(read("FTX/4", released), Some(text("a+b'c:d?e")));
        assert_eq!(read("FTX/4/2", released), Some(text("f")));
        assert_eq!(read("UNZ/2", released), Some(text("R")));
        let advised =
            "UNA|^,! ~UNB^UNOC|3^S^R^260907|1345^REF~FTX^AAI^^^Price is 5!^ per unit~UNZ^0^REF~";
        assert_eq!(read("FTX/4", advised), Some(text("Price is 5^ per unit")));
        assert_eq!(read("UNB/1/2", advised), Some(text("3")));
        assert_eq!(
            read("FTX+AAI/4", advised),
            Some(text("Price is 5^ per unit"))
        );
        let lines = "UNB+UNOC:3+S+R'\r\nUNH+1+ORDERS:D:24A:UN'\n  BGM+220+PO-1+9'\nUNZ+1+R'\n";
        assert_eq!(read("UNH/2/1", lines), Some(text("ORDERS")));
        assert_eq!(read("BGM/3", lines), Some(text("9")));
        // A space in UNA4 is no release character: `?` is a character.
        let unreleased = "UNA:+.  'UNB+UNOC:3+S+R'FTX+AAI+++Why? Because'UNZ+0+R'";
        assert_eq!(read("FTX/4", unreleased), Some(text("Why? Because")));
        assert_eq!(read("UNZ/2", unreleased), Some(text("R")));
    }

    #[test]
    fn a_malformed_interchange_is_refused_in_the_syntax_s_words_wherever_it_is_malformed() {
        let said = |path: &str, text: &str| {
            refusal(path, text)
                .strip_prefix("not an EDI interchange: ")
                .map(str::to_string)
        };
        // The head is refused in the shape's words, as the shape reads it.
        let short = Some("a UNA shorter than its nine characters".to_string());
        assert_eq!(said("UNB/1", "UNA:+.?"), short);
        let open = Some("a segment without its terminator".to_string());
        assert_eq!(said("UNB/1", "UNB+X"), open);
        assert_eq!(
            said("UNB/1", "un+X'"),
            Some("\"un\" is not a segment tag".into())
        );
        let released = Some("the text ends on a release character".to_string());
        assert_eq!(said("UNZ/1", "UNB+1'UNZ+1?"), released);
        assert_eq!(said("UNB/1", ""), Some("no segment at all".into()));
        assert_eq!(
            said("ST/1", "ISA*00*~"),
            Some("an ISA shorter than its 106 characters".into())
        );
        let unterminated = PURCHASE.trim_end_matches('~');
        assert_eq!(said("IEA/1", unterminated), open);
        let untagged = PURCHASE.replace("BEG*", "beg*");
        assert_eq!(
            said("SE/1", &untagged),
            Some("\"beg\" is not a segment identifier".into())
        );
        // A read walks on past its answer to the end, so what is malformed
        // after it is refused too, as the whole interchange read was.
        let cut = "UNB+UNOC:3+S+R'UNH+1+ORDERS:D:96A:UN'BGM+220";
        for path in ["UNB/1", "UNH/2/1", "BGM/2", "QTY/1"] {
            assert_eq!(said(path, cut), open, "{path}");
        }
        let untagged_said = Some("\"beg\" is not a segment identifier".to_string());
        assert_eq!(said("ST/1", &untagged), untagged_said);
        let released_late = "UNB+UNOC:3+S+R'UNH+1+ORDERS:D:96A:UN'UNZ+1+R?";
        assert_eq!(said("UNB/1", released_late), released);
    }

    /// Every path into `interchange` the tree a write edits answers, read
    /// by the walk: each segment by its tag and occurrence, and by its
    /// qualifier where it has one, every element and component and one
    /// past each.
    fn walked_as_the_tree_reads(interchange: &str) {
        let tree = Interchange::read(interchange).expect("reads");
        let segments = tree.segments();
        for (at, segment) in segments.iter().enumerate() {
            let tag = &segment.tag;
            let before = segments[..at].iter().filter(|s| &s.tag == tag).count();
            let qualifier = segment.simple(1);
            let mut heads = vec![format!("{tag}#{}", before + 1)];
            if !qualifier.is_empty() && !qualifier.contains(['/', '#', '+']) {
                let same = segments[..at]
                    .iter()
                    .filter(|s| &s.tag == tag && s.simple(1) == qualifier)
                    .count();
                heads.push(format!("{tag}+{qualifier}#{}", same + 1));
            }
            for head in heads {
                for element in 1..=segment.elements.len() + 1 {
                    let components = segment.element(element).len();
                    for component in 1..=components + 1 {
                        let path = format!("{head}/{element}/{component}");
                        let expected = segment
                            .element(element)
                            .get(component - 1)
                            .map(|found| text(found));
                        assert_eq!(read(&path, interchange), expected, "{path}");
                    }
                }
            }
        }
    }

    #[test]
    fn every_path_reads_by_the_walk_what_the_whole_interchange_holds() {
        walked_as_the_tree_reads(ORDERS);
        walked_as_the_tree_reads(PURCHASE);
        walked_as_the_tree_reads(
            "UNA|^,! ~UNB^UNOC|3^S^R^260907|1345^REF~FTX^AAI^^^Price is 5!^ per unit~UNZ^0^REF~",
        );
        walked_as_the_tree_reads(
            "UNB+UNOC:3+PARTY-A:ZZZ+SYSTEM-TEST:ZZZ+261111:0905+A0'\nUNH+1+ORDERS:D:24A:UN'\n\
             BGM+220+PO-0+9'\nLIN+1++4006381333931:SRS'\nQTY+21:0:PCE'\nUNS+S'\nUNT+6+1'\n\
             UNZ+1+A0'\n",
        );
    }
}
