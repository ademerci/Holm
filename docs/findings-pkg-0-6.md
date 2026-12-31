# Findings of package 0.6 (dialler)

Gaps and readings of `dialler.md` that the builder did not guess beyond what is written here. Each waits for the planner.

1. **Edge check: `rustls-webpki` reaches `aws-lc-rs` on Linux.** `xtask edges` reports
   `holm-net: forbidden in tree: aws-lc-rs (via holm-net -> rustls-platform-verifier -> rustls-webpki -> aws-lc-rs) (linux)`
   (and `aws-lc-sys`, and the same from `holm`). This is the guess written under *Not in this document* of `crates.md`:
   F1 needs `rustls-webpki` under *Allowed below* for the `aws-lc-rs` row, with the planner's word. Not changed here.
2. **Edge check: `ring` below `rustls-webpki`.** `xtask edges` reports
   `holm-net: forbidden in tree: ring (via holm-net -> rustls -> rustls-webpki -> ring)`. `cargo tree --target all -i ring`
   shows that `ring` is not built: the optional dependency is not switched on (the `ring` feature of `rustls-webpki` is
   off), but `cargo metadata` lists it in the resolve node. The checker reads every resolve edge, so it counts a crate that
   is never compiled. Either the checker skips optional dependencies whose feature is off (package 0.1's code), or F1
   names the case. Not changed here.
   **Settled (planner, 38ca838):** 1 is allowed in F1. For 2, `xtask edges` now drops a resolve edge to an optional
   dependency that no enabled feature switches on (`dep:x`, `x/f` or the implicit `x`; a weak `x?/f` does not), the
   case behind `rustls-webpki`'s `alloc = ["ring?/alloc"]`. `ring` stays forbidden; if it is ever built, F1 fails.
   Test: `optional_dependency_only_when_switched_on` in `xtask/src/tests.rs`.
3. **`check_server` (`formats-identity.md` 6.4) is named as a function of `holm-base`.** `holm-base` is being filled by
   package 0.2 at the same time. Built: the function in `holm-net` (`dialler::check_server`), to move into `holm-base`
   when that package lands; `holm-account` cannot call it from here.
4. **Basic sign-in header needs base64.** The base64 kinds of `formats-basics.md` come with package 0.2. Built: a small
   local encoder in the dialler (standard alphabet with padding, RFC 7617), to be replaced by `holm-base`'s.
5. **Helper threads.** `crates.md` says `holm-net` gets the program's `spawn` as a plain function for its own threads. The
   dialler's parts list (*Inputs and outputs*) does not name it. Built: `std::thread::spawn`; a `spawn` part can be added
   when `holm` builds the dialler.
6. **Linux proxy rules live in `holm-net`.** Step 2 gives the rules for the environment variables, which the Linux backend
   applies, but the backend has no edge to `holm-net`. Built: `env_proxy`, `parse_proxy_value` and `no_proxy_matches` as pure
   functions in `holm-net` (tested by T12); where the backend's copy lives is open.
7. **`Cover` on Windows.** The table marks the row "(Linux)" and *Windows and Linux* says "not used". Built: on Windows
   a `Cover` dial is `NotListed`.
8. **A target of `Antigravity` that is an IP address other than `127.0.0.1`** is not named; built as `NotListed`
   (a name is `NotLocal`, as written).
9. **A dev address given as a name** (`http://localhost:8080`): step 1 says it "must be this computer or its network
   (step 6 rules)". Built: the name is looked up and every address must pass step 6, else `NotLocal`.
10. **Test certificates.** T7 and T8 need a test root. Built: a test root, a leaf for `api.github.com` and a leaf for
    `other.example`, made once with `openssl` for these tests only, kept under `crates/holm-net/tests/fixtures/`. The root's
    key was not kept. They are added only as `test_roots` of a dialler built in the test.

## Not done in this package

- `request` (the one HTTP function, with `ureq`): not built; it needs `ureq` with its own connector and belongs with its
  first caller's package, or a follow-up of this one.
- T2 and the core part of T3 (one simulated day of the core): need the core and the program (waves 0.3 and later).
- T7 as written (a proxy set as the *system* proxy on a CI runner, through the backends' `Proxy` trait): needs the
  backends (wave 1). Built instead: the same check with the proxy answer given to the dialler and a loopback proxy and
  test double (T7, T8, T9 in `crates/holm-net/tests/dialler.rs`).
- The WinHTTP and GNOME/KDE readers of step 2 are backend code (wave 1).
