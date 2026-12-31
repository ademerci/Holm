# Findings of package 0.2 (basic formats, `holm-base`)

Gaps and choices met while building `formats-basics.md`; for the planner.

1. **Strict reader without `serde`.** The document says the reader splits a document with a `serde` visitor over
   `serde_json` (`raw_value`). `holm-base` has its own small strict parser instead, because the rules need things that
   visitor cannot give in one pass: a lone surrogate escape refused in a name of an object that is read but accepted in a
   skipped value (J25, J26, J29, J30), bad UTF-8 ignored in a skipped value or a member name but refused in a read text or
   key (J33 to J35, J41), and a depth limit of 64 (`serde_json` stops at 128). `crates.md` already names a small reader of
   Holm's own in `holm-base` for the lenient formats, so `serde` and `serde_json` are not named by `holm-base` for now.
   Decide: keep this, or change `formats-basics.md` and the `crates.md` rows.
2. **Letters (7.4).** The test that compares `unicode-general-category` with the recorded category of all 65,536 units
   cannot be written yet: the record of section 9 (*reference data* job) does not exist. Spot checks only.
3. **Lengths (7.1).** Same: the per-scalar record of `a`+`c` and `c`+`a` does not exist yet; L1 to L4 are tested.
4. **Floats (3.3).** The table of 10,000 .NET-written doubles and floats does not exist; tested are the examples of 3.3
   and that 20,000 random values read back to the same bits.
5. **Times before 0001** in a `DateTime` (section 4, reading item 3) are clamped to `0001-01-01T00:00:00` as written;
   no vector exists (needs a computer west of UTC).
6. **Whitespace inside a JSON bytes member** (5 item 12) is taken as the four characters of 6.2 item 1; the document
   does not name the set there.
7. **Base32 reading** is per contract (6.5); only writing is in `holm-base`.
