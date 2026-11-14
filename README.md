# xmip-core-path-edi

The `edi` path technology, a technology of
[xmip-core-path](https://github.com/IlleNilsson/xmip-core-path). It carries
`EdiLanguage`, the `PathLanguage` for the language `edi`: a segment, element
and component of an EDIFACT or X12 interchange, read for promote, route and
process and written for demote. A path is
`TAG[+QUALIFIER][#N]/ELEMENT[/COMPONENT]`, every number from 1 — `BGM/2`,
`NAD+BY/2/1`, `REF#2/2`.

**A read cuts only its segment** (ADR-0066, amendment 2026-11-14). The
Stream's own text, borrowed and never copied, is walked a segment at a time
by the contract technologies' one walk — `xmip-core-contract-edi-edifact`'s
in the service characters the `UNA` advises or the default set, releases
honored, or `xmip-core-contract-edi-x12`'s with the separators its `ISA`
declares. Only a segment of the path's tag is cut into its elements and
components, to compare a qualifier or to answer; past the one the path
points at, the walk goes on to the end of the interchange and cuts nothing,
so a malformed interchange is refused wherever it is malformed, in the
syntax's words, as before — a short `UNA` or `ISA`, a bad tag, a text ending
on a release, a last segment without its terminator. The interchange is
never read into a tree to answer a path.

**A write needs the whole interchange.** It reads the interchange into the
syntax's tree, by the same walk, replaces one component, padding an element
or component past the end, and writes the interchange again in its own
service characters, releasing what EDIFACT must release and refusing in X12
a value that carries a separator, a new Stream (ADR-0013). A read and a write
choose their segment by one function.

**Measured** (`tests/measured`, the fastest of five over five hundred
Messages, each read as a node reads it, beside the same text read whole
into the tree in the same rounds): `UNH/2/1` of the order the root's
`carried` program routes, 4 to 5 µs against the tree's 15 to 18 µs, held
under the millisecond; of the same order grown to 20,006 segments, the walk
being load in proportion to the interchange, 2 to 6 ms against the tree's
40 to 68 ms, held to a third of the tree's. The figures are taken on a
machine carrying other work.

## Toolchain

`rust-toolchain.toml` pins the toolchain for the whole estate. Do not change it
here.

## Verification

The included workflow is manual-only and calls the versioned shared workflow at
`IlleNilsson/.github@v1`.
