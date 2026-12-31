# Findings of package 0.7 (view models)

Gaps found while building `holm-view` from `view-models.md`. Nothing here was guessed into code.

1. **`Pixels` and `FieldId` were missing in `holm-base`.** `FieldId(u32)` is fully specified and was added.
   `Pixels` is not specified anywhere (fields, colour format). `PixelsId<P>` is therefore generic over the
   pixel type; the media package fixes `P` when it defines `Pixels`.
2. **`SettingName` is not enumerable from the docs.** `hub.md` says it has "one variant per row of the
   chapter's switch table", but that table is not in `docs/`. The drafts (`SettingDrafts<S>`, `HubWindow<S>`)
   are generic over it; the hub package defines the enum.
3. **Profile cleaning and `default_face`.** D1 needs the cleaning of `friends.md` F1 (limits of name and status)
   and D3.1 `default_face` in `holm-base`; neither the limits nor the face rule are in this package's
   document. The draft functions take the cleaning function as an argument; `default_face` is left to the
   friends package.
4. **Tests that need other areas.** These rows of *Tests* need the core, the hub, chat, account or the UI and
   are not provable in `holm-view` alone: "Hub closed, chat message arrives", "Reaction intent for a deleted
   message id" (C1), "`Chat::Front`, a sync: no `UserAct`" (intent rule 4, `core::intent`), "*Reset* on
   Weather, *Apply*" across pages, "The sign-in switch fails during *Apply*", "Authenticator switched on through
   the Start page", "`Paste` into a password field", "General shown, the account raises its question",
   "Sign-in form typed, other page, back", "Self-test with hand-written views", and the question queue of
   `hub.md` S4. `holm-view` provides the pieces (`ViewSlot`, `ChatDrafts`, `SentField`, `SettingDrafts`,
   `HubWindow`); the owning packages wire and test them.
5. **`zeroize` with `derive` fails the duplicate ban.** `crates.md` lists `zeroize` 1.9.2 with feature
   `derive`; `zeroize_derive` 1.5.0 pulls a second `syn`, and `cargo deny` refuses it. `holm-base` needs only
   `Zeroizing`, so it takes `zeroize` without `derive`. The crate that first needs the derive (crypto, data,
   account) has to settle this with the planner.
