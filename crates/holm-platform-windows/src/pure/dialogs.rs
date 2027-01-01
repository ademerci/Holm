//! File dialogs (C.30): what each pick allows.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Files,
    Design,
    Code,
    Program,
}

/// Several files, and the filters as (name, spec) of `COMDLG_FILTERSPEC`; no filter means any file.
pub fn rules(p: Pick) -> (bool, &'static [(&'static str, &'static str)]) {
    match p {
        Pick::Files => (true, &[]),
        Pick::Design => (false, &[("Design", "*.json")]),
        Pick::Code => (false, &[("Codes", "*.json;*.txt;*.uri;*.2fas")]),
        Pick::Program => (
            false,
            &[
                ("Programs", "*.exe;*.lnk;*.url;*.appref-ms"),
                ("All files", "*.*"),
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        assert_eq!(rules(Pick::Files), (true, &[][..]));
        assert_eq!(rules(Pick::Design).1, [("Design", "*.json")]);
        assert_eq!(rules(Pick::Code).1[0].1, "*.json;*.txt;*.uri;*.2fas");
        let (many, f) = rules(Pick::Program);
        assert!(!many);
        assert_eq!(f.len(), 2);
    }
}
