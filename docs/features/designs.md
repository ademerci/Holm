# Designs, look, custom controls, Verity, Winter (DSN)

What Holm looks like: 25 built-in designs and designs the user imports, an accent colour, two layouts (classic and instrument), fonts, icons and every control Holm draws itself. It also holds the playful parts: the sky behind the idle open notch, Verity (a small yellow smiley who lives in the notch), the winter effects in December and the hidden "jelly" wobble.

Features: 41 (0 from the delta or the second pass). Owner decisions: 15.

The findings of the delta and the second pass are folded into the features they complete.

Words used below. Colours are `AARRGGBB` hex (`RRGGBB` = opaque); "ink `14`" means the design's ink colour with alpha hex 14. Sizes are device-independent px. *Holm window*: the window with settings, chat and friends. *Ink*: the colour of text and icons. *Wash design*: a design in which the cover of the playing song colours the notch. *Id*: the name a design is saved under. *Old Holm*: 2.10.1 or earlier. The exact shapes and fine measures of drawings (glass rim, hills, dot letters, sky, houses, sleigh, hats and so on) are in the section *Drawing measures* after the features, under the same ID. All looks here were read from the drawing code, not compared with pictures: reference pictures of 2.10.1 are needed to accept the drawn parts.

## Features

### DSN-001 Built-in designs
- **Behaviour:** 25 designs, always in this order. `classic` is the default. A design sets the notch fill, edge, ink, accent, window colours, corners, font, capitals, glass, hard shadow, cover wash and layout. In the tables `–` means "not set": then the derived values below apply; for edge and hard shadow it means none, for the toggle colour the accent.

| Id | Name | Description | Layout | Wash | Font | Caps | Corners | Glass | Hard shadow |
|---|---|---|---|---|---|---|---|---|---|
| `classic` | Classic | Holm as it always was: black, round, the cover's colours | classic | yes | sans | no | 14 | no | – |
| `festive` | Festive | Midnight-blue surfaces and frosted accents | classic | yes | sans | no | 14 | no | – |
| `instrument` | Instrument | Black with white ink, small corners, tools as words | instrument | no | sans | no | 4 | no | – |
| `frosted` | Frosted Glass | Milky glass the desktop shimmers through | classic | no | sans | no | 18 | yes | – |
| `neon` | Neon | Glowing lines instead of surfaces | instrument | no | sans | yes | 10 | no | – |
| `paper` | Paper | Light and warm like paper, serif headings | classic | no | serif | no | 14 | no | – |
| `terminal` | Terminal | Everything in monospace, green on black | instrument | no | mono | no | 0 | no | – |
| `brutalist` | Brutalist | Thick black lines, hard shadows, loud | instrument | no | sans | yes | 0 | no | FF000000 |
| `aurora` | Aurora | Northern lights in the notch, very round | classic | no | sans | no | 22 | no | – |
| `liquid` | Prism Glass | Silver glass, polished edges and clear lens controls | classic | no | sans | no | 24 | yes | – |
| `material` | Material | Soft pastel surfaces, thick bars, pill buttons | classic | no | sans | no | 28 | no | – |
| `mica` | Mica | Tinted like Windows 11, small corners, a line for the accent | classic | no | sans | no | 8 | yes | – |
| `dotmatrix` | Dot Matrix | Black and white, wide capitals, one red dot | instrument | no | mono | yes | 16 | no | – |
| `hardware` | Hardware | Industrial grey, orange keys, tiny labels | instrument | no | mono | yes | 6 | no | – |
| `aero` | Frutiger Aero | Blue skies, green hills and glossy water bubbles | classic | no | sans | no | 16 | no | – |
| `retro98` | Retro 98 | Grey 3D edges and a blue title bar | classic | no | sans | no | 0 | no | – |
| `pocket` | Pocket | Four greens and a pixel feel | instrument | no | mono | yes | 0 | no | FF0F380F |
| `album` | Album | The cover's colours flow strongly into the notch | classic | yes | sans | no | 10 | no | – |
| `blueprint` | Blueprint | Cyan drafting lines on engineer’s blue, with monospaced labels | instrument | no | plex | yes | 3 | no | – |
| `matcha` | Matcha | Pale celadon, forest-green ink and rounded ceramic surfaces | classic | no | sans | no | 26 | no | – |
| `kiln` | Kiln | Fired clay, cream lettering and a copper lip | classic | no | sans | no | 12 | no | – |
| `nocturne` | Nocturne | Plum velvet with lavender serif type | classic | no | spectral | no | 18 | no | – |
| `signalbox` | Signal Box | Enamel yellow, square keys and railway-red switches | instrument | no | sans | yes | 2 | no | FF493820 |
| `marginnotes` | Margin Notes | Terracotta margin rules on warm ivory, with bookish serif type | classic | no | spectral | no | 10 | no | – |
| `commanddeck` | Command Deck | Graphite panels, blue cursor marks and monospaced tool labels | instrument | no | plex | no | 6 | no | – |

  *Wash*: DSN-008 and DSN-024. `album` darkens the cover less (factor 0.55), all others use 1. An edge without a stated width is 1.5.

| Id | Notch fill | Kind | Edge / width | Ink | Accent | On accent | Toggle | Ink:panel |
|---|---|---|---|---|---|---|---|---|
| `classic` | FF000000 | solid | – | FFFFFFFF | FF0A84FF | FFFFFFFF | FF30D158 | 16.6 |
| `festive` | FF20394F → FF111B2D | vertical | FF36556D / 1 | FFF3F8FF | FFB7E5F4 | FF0B0B0C | FF86CFAF | 15.0 |
| `instrument` | FF000000 | solid | – | FFF2F2F2 | FFF2F2F2 | FF0B0B0C | – | 17.6 |
| `frosted` | C0343A48 → A8202430 | vertical | 59FFFFFF / 1 | FFFFFFFF | FF7FB2FF | FF0B0B0C | – | 14.4 |
| `neon` | FF07040D | solid | FFFF2BD6 / 1.5 glow | FFE9E4FF | FF22F0FF | FF0B0B0C | – | 16.5 |
| `paper` | FFFBF8F2 | solid | – | FF2B2724 | FFC2410C | FFFFFFFF | – | 14.0 |
| `terminal` | FF020402 | solid | FF1D5A2E / 1 | FF39FF7A | FF39FF7A | FF0B0B0C | – | 15.4 |
| `brutalist` | FFFFFFFF | solid | FF000000 / 3 | FF000000 | FFFF4D00 | FFFFFFFF | – | 21.0 |
| `aurora` | FF00785A → FF036A9A → FF6A1590 → FF9A4410 → FF00785A | conic | – | FFFFFFFF | FF03E1FF | FF0B0B0C | – | 19.5 |
| `liquid` | CCF4F7FB → B6E7EBF1 → C2DDE4EE | vertical | – | FF121A24 | FF005CAA | FFFFFFFF | FF249552 | 14.8 |
| `material` | FFE8DEF8 | solid | – | FF1D192B | FF6750A4 | FFFFFFFF | – | 15.5 |
| `mica` | E6202834 | solid | 14FFFFFF / 1 | FFFFFFFF | FF60CDFF | FF0B0B0C | – | 14.8 |
| `dotmatrix` | FF000000 | solid | FF2A2A2A / 1 | FFFFFFFF | FFD71921 | FFFFFFFF | FFFFFFFF | 21.0 |
| `hardware` | FFE4E4DF | solid | – | FF1A1A1A | FFFF5A00 | FFFFFFFF | – | 13.6 |
| `aero` | FF74CEFF → FFCEF8FF → FF83E6FA → FF36B8EA | vertical | FFE2FCFF / 1 | FF0A2B43 | FF075C9D | FFFFFFFF | FF437D14 | 13.0 |
| `retro98` | FFC0C0C0 | solid | FF808080 / 2 | FF000000 | FF000080 | FFFFFFFF | – | 11.5 |
| `pocket` | FF9BBC0F | solid | FF306230 / 3 | FF0F380F | FF0F380F | FFFFFFFF | – | 6.0 |
| `album` | FF121212 | solid | – | FFFFFFFF | FF1ED760 | FF0B0B0C | – | 17.8 |
| `blueprint` | FF183D68 | solid | FF739FC5 / 1 | FFE6F5FC | FFA8EDFF | FF0B0B0C | – | 11.2 |
| `matcha` | FFE8EED7 → FFC4D7B5 | vertical | – | FF203C30 | FF35634A | FFFFFFFF | – | 10.0 |
| `kiln` | FF713E32 → FF4B2924 → FF392625 | diagonal | FFCC8966 / 1 | FFFFEFDF | FFFFBA86 | FF0B0B0C | – | 11.6 |
| `nocturne` | FF392B46 → FF221D32 | vertical | – | FFF0E6F9 | FFD6B2EE | FF0B0B0C | – | 12.3 |
| `signalbox` | FFFFD65C | solid | FF332C21 / 2 | FF241F19 | FF9F2B1E | FFFFFFFF | – | 13.3 |
| `marginnotes` | FFF7F2E9 → FFEDE3D5 | vertical | FFB9987F / 1 | FF302923 | FFA24429 | FFFFFFFF | – | 12.9 |
| `commanddeck` | FF232932 → FF14171D | vertical | FF526475 / 1 | FFE8EEF5 | FF8CC8FF | FF0B0B0C | – | 14.5 |

  Gradients run evenly from the first to the last colour, except `aero` (at 0, .32, .67, 1) and `liquid` (colours 1, 2, 2, 3 at 0, .20, .70, 1). The conic fill is centred at 50 % / 15 % and starts at 200°.

| Id | Panel | Sidebar | Card | CardStrong | Hover | Selected | Line | WindowEdge | Dim | Faint |
|---|---|---|---|---|---|---|---|---|---|---|
| `classic` | FA1E1E20 | FF171719 | – | – | – | – | – | – | – | – |
| `festive` | FF142235 | FF101B2B | FF20324A | – | – | FF304C63 | FF3C5369 | – | FFB5C6D8 | FF96AAC2 |
| `instrument` | FF0B0B0C | FF000000 | FF141416 | FF1C1D20 | FF121214 | FF1C1D20 | FF26272A | FF26272A | FF8A8C91 | FF5C5E63 |
| `frosted` | B8262A34 | 40FFFFFF | 1FFFFFFF | – | – | – | – | – | – | – |
| `neon` | FF07040D | FF0B0614 | 00000000 | – | – | – | 5522F0FF | – | FFA99BD6 | – |
| `paper` | FFFBF8F2 | FFF3EEE5 | FFFFFFFF | – | – | – | FFECE5D8 | FFE3DBCC | FF7A6F63 | – |
| `terminal` | FF020402 | FF030803 | 00000000 | – | – | – | FF1D5A2E | – | FF1FAE4F | – |
| `brutalist` | FFFFFFFF | FFF4E04D | FFFFFFFF | – | – | FFFF4D00 | FF000000 | – | FF333333 | FF555555 |
| `aurora` | FF0B0C16 | FF080912 | 0DFFFFFF | – | – | – | – | – | – | – |
| `liquid` | CDE8ECF1 | 3CF9FCFF | 40FFFFFF | 64FFFFFF | 201A507D | 385577A1 | 30415570 | 805F6E80 | FF273344 | FF303E4E |
| `material` | FFF7F2FA | FFF3EDF7 | FFECE6F0 | – | – | FFE8DEF8 | 00000000 | – | FF49454F | – |
| `mica` | D8202834 | 14FFFFFF | 0DFFFFFF | – | – | – | – | – | – | – |
| `dotmatrix` | FF000000 | FF000000 | 00000000 | – | – | – | FF2A2A2A | – | FF8A8A8A | – |
| `hardware` | FFE4E4DF | FFD6D6D0 | 00000000 | – | – | FFFF5A00 | FFC5C5BF | – | FF5A5A55 | – |
| `aero` | FFDFF6FF | FF9DE4FA | FFF4FCFF | FFC0EBFF | FFD6F6FF | FFC7F48A | FF8EC6D9 | FF4D9AC2 | FF214A63 | FF315870 |
| `retro98` | FFC0C0C0 | FFFFFFFF | FFC0C0C0 | – | – | FFA6CAF0 | FF808080 | FFFFFFFF | FF404040 | FF707070 |
| `pocket` | FF9BBC0F | FF8BAC0F | 00000000 | – | – | FF8BAC0F | FF306230 | – | FF306230 | FF4E7A2A |
| `album` | FF181818 | FF000000 | FF242424 | – | – | FF282828 | – | – | FFB3B3B3 | – |
| `blueprint` | FF163557 | FF102C4C | FF1C4063 | – | – | FF28547A | FF456A8D | – | FFB2CFDF | FF9DBBCC |
| `matcha` | FFE6EDDD | FFD1DECB | FFF3F5EA | – | – | FFBED4B7 | FFA7BEA4 | – | FF405B4C | FF516958 |
| `kiln` | FF432B27 | FF34231F | FF53352E | – | – | FF70483A | FF825B4C | – | FFE5C6B4 | FFCFAE9D |
| `nocturne` | FF2C2438 | FF221D2E | FF393044 | – | – | FF50405F | FF5B4969 | – | FFCCBFD6 | FFB7A7C5 |
| `signalbox` | FFFFE6A2 | FFF6C954 | FFFFF0C8 | – | – | FFF0BB46 | FF907740 | – | FF554731 | FF685737 |
| `marginnotes` | FFF7F3EA | FFECE4D7 | FFFCFAF4 | – | – | FFE9D4BF | FFD5C4AF | – | FF5F5146 | FF726254 |
| `commanddeck` | FF191D24 | FF12151A | FF20262F | – | – | FF2F4053 | FF384350 | – | FFB6C1CF | FF96A7BA |

  Derived when not set: card = ink `14`; strong card = ink `1F`; hover = ink `10`; selected = ink `26`; line = ink `14`; window edge = the edge colour if there is one, else ink `2E`; dim = ink `99`; faint = ink `66`; toggle = accent. A design counts as dark if its ink is light (luminance over 0.5).
- **Edge cases:** Three ids differ from what the name suggests and must keep working: Prism Glass is `liquid` (it was called Liquid Glass before 1.15.1), Frutiger Aero is `aero`, Festive is `festive`. Festive is an ordinary design all year and does not switch winter effects on (DSN-025). `frosted`, `mica` and `liquid` have see-through notch fills. The description shown for a design must match what is drawn. In the notch, secondary text is ink `A6` and faint text ink `66` in every design; the dim and faint colours of the table are for the Holm window. Only Prism Glass uses its own opaque dim and faint colours in the notch too.
- **Platform:** both; only the blur behind glass differs (DSN-005).
- **Acceptance:**
  - Given each of the 25 ids as `Design`, when Holm starts, then it runs in that design with the values above.
  - Given no saved design, then Classic runs.
  - Given a settings file with `"Design":"liquid"`, then Prism Glass runs.
  - Given any design, then every feature its description names can be seen.
- **Old behaviour:** Some descriptions promise what is not drawn: Retro 98 has no title bar and no 3D edges (only a grey line), Material has no thicker bars, Mica has no accent line of its own, Dot Matrix has no red dot (only a red accent). The old agent guide says 24 designs; there are 25.
- **Status:** `decide` (descriptions that promise more than is drawn)
- **Source:** `analysis/designs.md DSN-001`; P2C C216, C221, C230, C242, C316; P2S T301; `DesignTests.Every_built_in_design_has_its_own_id_and_readable_ink`, `DesignTests.New_designs_load_from_settings_and_support_readable_JSON_derivatives`

### DSN-002 Choosing a design (Settings › Design)
- **Behaviour:** The page shows a tile per design, built-in ones first, then imported ones. A tile is 132×84 in the design's own colours: a small notch at the top (64×16), the name in the design's font (in capitals if the design uses them) and an accent bar. Pointing at it shows the description. The chosen tile has a 2.5 px border in the accent colour. A click saves `Design` at once and marks the tile. The banner "Restart Holm to apply your changes." with **Restart now** appears; the design changes at the next start.
- **Edge cases:** The marked tile is always the saved choice, also after leaving the page and coming back; while it differs from the running design, the banner stays. Clicking the design that already runs shows no banner. Only the left button chooses. Each tile has its name for screen readers. Order of the page: banner; design tiles; accent colour (DSN-004); own designs (DSN-007) with *Import a design…*, *Copy AI prompt* and the line for messages. Measures of the tile: *Drawing measures*.
- **Platform:** both.
- **Acceptance:**
  - Given Classic runs, when the Neon tile is clicked, then `Design` is `neon`, the banner shows and the notch stays Classic; after **Restart now** Holm runs in Neon.
  - Given Neon was chosen but Holm not restarted, when the page is left and opened again, then Neon is marked and the banner shows.
- **Old behaviour:** After coming back to the page the running design was marked and the banner was gone, although another one was saved. Any mouse button chose. A click on the running design also asked for a restart. Tiles had no name for screen readers. Design names are English in every language; that stays, only the descriptions are translated.
- **Status:** `decide` (restart, or change at once; fixed either way: the saved design stays marked, only the left button chooses, tiles have names)
- **Source:** `analysis/designs.md DSN-002`; P2C C221; P2S T143, T145, I074, P2S-012; P2T S-077; restart itself: OVL-043

### DSN-003 Which design runs, and the old instrument switch
- **Behaviour:** Holm runs the design saved in `Design`, whatever the case of its letters. If `Design` is empty, the old switch `InstrumentLook` decides: true means `instrument`, false means `classic`. This is needed only for settings files of old Holm: at its first start the new Holm writes the result into `Design`. From then on `InstrumentLook` has no influence on this computer.
- **Edge cases:** `Design` always wins over `InstrumentLook`. Ids starting with `custom-` (small letters) are looked up among the imported designs. An unknown id, or an imported design that is missing, broken or too big, gives Classic; the saved choice is kept, and the Design page says that the chosen design could not be loaded. `InstrumentLook` still travels through the account for old Holms; a value that arrives never changes the look here.
- **Platform:** both.
- **Acceptance:**
  - Given `{"InstrumentLook":true}`, then Instrument runs. Given `{"InstrumentLook":true,"Design":"neon"}`, then Neon. Given `{"Design":"gone"}`, then Classic, and `Design` is still `gone`.
  - Given two computers on one account, B with no chosen design, when old Holm on A sends `InstrumentLook` = true, then B keeps its look after a restart.
- **Old behaviour:** `InstrumentLook` was synced, `Design` and `AccentColor` were not. So one computer with the old switch on turned another one without a chosen design to Instrument at its next start. A design that could not be loaded became Classic without a word.
- **Status:** `keep, fix` (another computer can no longer change the look; a design that cannot be loaded is reported)
- **Source:** `analysis/designs.md DSN-003`; P2C C216, C224; P2T S-076, S-077; `DesignTests.Classic_stays_the_default_and_the_old_instrument_switch_still_counts`, `LookDefaultTests.The_classic_look_is_the_default`; sync list: SET-018

### DSN-004 Accent colour
- **Behaviour:** `AccentColor` (default empty: the design's own accent) replaces the accent of whatever design runs. Choices: the button "The design's own"; eight dots: Blue `#0A84FF`, Purple `#BF5AF2`, Pink `#FF375F`, Red `#FF453A`, Orange `#FF9F0A`, Yellow `#FFD60A`, Green `#30D158`, Graphite `#8E8E93`; a hex field; "Pick from screen". The chosen dot has a ring in the ink colour. A choice is saved at once and applies like a design (DSN-002). A chosen accent also colours switches that are on, so Classic's green switches take it.
- **Edge cases:** The hex field applies on Enter or when it loses focus, adds a missing `#`, takes exactly six digits and saves them in capitals. An empty field means the design's own; anything else brings the old text back. In the settings file `#RGB` and `#AARRGGBB` also work, the colour is always opaque, and nonsense is ignored. In wash designs the equaliser and seek bar keep the colour of the cover, whatever accent is chosen. The names of the dots are translated and available to screen readers. Dots are 28 px, 10 px apart, the ring 2 px.
- **Platform:** both.
- **Acceptance:**
  - Given Classic and `#FF9F0A`, then accent and switches are `FF9F0A`. Given `nonsense`, then the accent is `0A84FF` and switches are `30D158`.
  - Given `ff9f0a` is typed and Enter pressed, then `#FF9F0A` is saved. Given `#12` is typed, then the old text returns.
- **Old behaviour:** The names of the dots were English in every language and reached no screen reader.
- **Status:** `keep, fix` (names translated and readable)
- **Source:** `analysis/designs.md DSN-004`; P2C C222; P2S T141, I074, P2S-012 and *In no catalogue*; P2T S-078; `DesignTests.The_chosen_accent_replaces_the_designs_own`; picking from the screen: TLA-021

### DSN-005 Window colours, corners, glass and shadow
- **Behaviour:** The Holm window uses the design's colours. Its corners are the design's; rows and buttons use the classic corner size, made smaller in proportion for designs under 14. Its border is as wide as the design's edge, else 1 px. Around it lies a soft shadow (4 px down, blur 28, half black) or, with a hard shadow colour, a hard one (7 px right and down, no blur). Dialogs use the opaque panel colour mixed 8 % toward the ink. Status colours are the same in every design: green `30D158`, red `FF453A`, gold `FFC43D`.
  - *Glass* designs have no shadow margin; the window is see-through with the desktop blurred behind it where the system can do that, else plainly see-through. They have square window corners, except Prism Glass: corners 36, no border, and a floating sidebar (12 px inset, corners 24).
- **Edge cases:** Maximised: no margin, no round corners. The notch itself is never blurred; see-through fills simply show the desktop. Rows and buttons: the smaller of the classic corner size and that size x the design's corners / 14. The window keeps 16 px free around itself for the shadow.
- **Platform:** both. Blur depends on the system. On Windows the native window is cut to Prism's round shape, on Linux it is not. Which Linux desktops grant the blur is not known.
- **Acceptance:**
  - Given Brutalist, then the window has a hard black shadow 7 px right and down, and square corners.
  - Given Frosted Glass on a system without blur, then the window is see-through, and ink text on the panel reaches a contrast of 4.5 over a white and a black desktop.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-005`

### DSN-006 Readability
- **Behaviour:** Text stays readable in every built-in design, light or dark. Contrast is the WCAG ratio. Text on the accent is white if that reaches 3, else near-black `0B0B0C`. Text on badges and initials is black or white, whichever contrasts more. Rules for the built-in designs: ink on the panel at least 4.5; ink on the first notch colour at least 3; ink on an opaque selected row at least 3; ink on an opaque card at least 4.5.
- **Edge cases:** `aero`: notch colours, panel, sidebar and card are opaque and each reaches 4.5. `liquid`: ink, dim and faint text each reach 4.5 over a black and over a white desktop. `blueprint`, `matcha`, `kiln`, `nocturne`, `signalbox`, `marginnotes`, `commanddeck`, `festive`: 4.5 on every notch colour, the sidebar, cards and selected rows. Imported designs only have to pass DSN-007.
- **Platform:** both.
- **Acceptance:**
  - Given accent `0A84FF`, then text on it is white; given `F2F2F2` or `FFD60A`, then `0B0B0C`.
  - Given each built-in design, then the ratios above hold.
  - Given Frutiger Aero, then start page check boxes, account details, chat shortcuts, initials and unread badges are readable.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-006`; P2C C273; `DesignTests.Frutiger_aero_is_opaque_and_readable_across_the_notch_gradient`, `DesignTests.Saved_liquid_design_keeps_text_readable_over_light_and_dark_desktops`, `DesignTests.Text_on_the_accent_is_white_unless_it_cannot_be_read`, `DesignTests.New_designs_load_from_settings_and_support_readable_JSON_derivatives`

### DSN-007 Own designs from a JSON file
- **Behaviour:** "Import a design…" opens a file picker for one `*.json` file. A good file is kept with its text unchanged as `designs/<id>.json` in the data folder, chosen and saved; the page says "“{name}” is imported and chosen." and shows the restart banner. A bad file changes nothing and shows one line with the reason. "Copy AI prompt" copies an English text that explains the format to an AI ("Copied. Paste it into your AI and describe the look you want." or "The clipboard is busy; try again.").

| Key | Values | Wrong value |
|---|---|---|
| `name` (the only one needed) | text; longer than 40 characters is cut | missing, empty or not a text: refused |
| `description` | text; longer than 80 is cut | "Imported" |
| `base` | one of the 25 ids, exact spelling; else `classic` | unknown id refused; not a text: `classic` |
| `layout` | `classic`, `instrument` | unknown text refused; not a text: value of the base |
| `font` | `sans`, `mono`, `serif`, `plex`, `spectral` | as `layout` |
| `fillKind` | `vertical`, `diagonal`, `conic` | as `layout` |
| `fill` | a colour or a list; the first 8 count, an empty list = base | refused |
| `ink`, `accent`, `toggle`, `panel`, `sidebar`, `edge`, `shadow`, `card`, `cardStrong`, `hover`, `selected`, `line`, `windowEdge`, `dim`, `faint` | a colour; the accent is always opaque | refused, also `null` |
| `edgeWidth`, `corners`, `coverShade` | a number, brought into 0–4, 0–30, 0.2–1.5 | not a number: value of the base |
| `coverColors`, `glow`, `glass`, `caps` | true, false | value of the base |

- **Edge cases:**
  - Files that load in old Holm must load the same here, so the reader is as lenient: comments and a trailing comma are allowed, a byte order mark (UTF-8 or UTF-16) is accepted, damaged UTF-8 characters are replaced, unknown keys are ignored, keys are case-sensitive. Colours are `#RGB`, `#RRGGBB` or `#AARRGGBB` in either case. What a file leaves out comes from the base, looked up at every start, so changing a built-in design changes the designs built on it.
  - Control and invisible formatting characters are removed from name and description. The id is `custom-` plus the (cut) name in small letters, every character outside `a-z0-9` turned into `-`, none at the ends; a name without such characters gives `custom-design`. Rare characters outside `a-z0-9` may be treated differently by another Unicode version.
  - Refused as unreadable: ink alpha under `CC`; panel alpha under `80` (glass: under `40`); any notch colour under `80`; ink against panel under 2.5. Ink against the notch colours is not checked. If several keys are wrong, one is named.
  - Refused: over 64 KB, missing, or a link. A second design with the same id (the same name, or two names in Chinese, both `custom-design`) is replaced only after a question.
  - Files placed in the folder by hand work. At most 128 are looked at and 64 loaded, in the order of their names. Broken, too big and linked files are skipped, also a linked folder, and never hide the files after them. Of two files with the same id only the first is offered.
  - The special artwork of `liquid`, `aero`, `dotmatrix`, `blueprint`, `marginnotes` and `commanddeck` (DSN-012 to DSN-015) belongs to the built-in design. An import based on one of them takes its colours, corners and font, not its artwork. Its colours are then spread evenly (the special positions of `aero` and `liquid` belong to the built-in ids), and one based on `liquid` gets the ordinary glass window (square corners, normal border, no floating sidebar).
- **Platform:** both. On Linux the folder and the files are for the user alone (0700, 0600).
- **Acceptance:**
  - Given `{"name":"Ocean Night!","base":"instrument","corners":99,"edgeWidth":-3,"unknown":1,}`, then the id is `custom-ocean-night`, instrument layout, corners 30, no edge width.
  - Given `{"name":"x","accent":"blue"}`, then nothing is written and the reason names `accent`; the same for `"font":"Comic Sans"`, `"base":"nope"` and a missing `name`. Given `[1, 2]`, then the reason says a design is a JSON object. Given equal ink and panel, or see-through ink, panel or notch colours, then it is refused as unreadable.
  - Given a name with an invisible right-to-left mark and a bell character, then both are gone.
  - Given a name of 60 characters, then the design loads and its name has 40.
  - Given 75 good files, then 64 are offered. Given one unreadable file among good ones, then all good ones are offered.
  - Given an imported "Ocean", when another "Ocean" is imported, then Holm asks first; on "no" the first file is unchanged.
- **Old behaviour:** When two files had the same id, the list showed both and marked both. There is no way to remove a design in the app. The reasons were English in every language. The prompt left out `cardStrong`, `hover`, `selected`, `windowEdge`, `coverShade` and `#RGB`.
- **Status:** `keep, fix` (nothing is overwritten unasked, one bad file hides no others, reasons are translated)
- **Source:** `analysis/designs.md DSN-007` and its *Compatibility contract* 1 and 2 (exact reading rules, error order, texts); P2C C223, C242, C364; P2S T142, T144, T302 and *In no catalogue*; storage: SET-026; `DesignTests.An_imported_design_starts_from_its_base_and_keeps_values_in_range`, `DesignTests.A_broken_design_says_what_is_wrong`, `DesignTests.Colours_read_in_three_lengths`, `DesignTests.New_designs_load_from_settings_and_support_readable_JSON_derivatives`, `ClientPlatformSecurityTests.Design_Parse_rejects_transparent_ink_panel_and_fill_stops`, `ClientPlatformSecurityTests.Design_Parse_strips_control_and_bidi_override_characters`, `ClientPlatformSecurityTests.Design_LoadImported_caps_at_64_files_and_skips_symlinks`

### DSN-008 Cover colours on the notch (wash)
- **Behaviour:** In wash designs (`classic`, `festive`, `album`, imports with `coverColors`) the cover of the song fills the notch, heavily blurred and under a black layer, while music plays, or while the notch is open with a song. A new cover fades in over the old one in 700 ms (sine, slowing down); without a cover it fades out in 500 ms (linear). The black layer is stronger for bright covers (opacity 0.25 to 0.8, times the design's factor). Equaliser, seek bar and lit shuffle or repeat take a colour from the cover; in other designs they take the accent.
- **Edge cases:** Animations off: at once. If covers change quickly, the newest stays. No cover: no wash. The cover lies over the grids and surface details (DSN-014, DSN-015) and under edge and rim. The volume slider in the open notch is ink in wash designs and accent in the others. The closed volume pop-out has the colour of the seek bar while music plays, else ink.
- **Platform:** both.
- **Acceptance:**
  - Given Instrument, when a song with a cover plays, then the notch keeps its fill.
  - Given Classic and an all-white cover, then the black layer is 0.78; given a black one, 0.25.
  - Given Neon and no song since the start, when the notch opens, then the volume slider is in the accent colour.
- **Old behaviour:** In designs without wash (except Prism Glass) the volume slider was ink until the first song since the start had shown, then accent.
- **Status:** `keep, fix` (the volume slider has its colour from the start)
- **Source:** `analysis/designs.md DSN-008`; exact maths: MED-006, MED-007; P2C C002

### DSN-009 Classic and instrument layout
- **Behaviour:** Every design uses one of two layouts.

| Part | Classic | Instrument |
|---|---|---|
| Tool row | 32×32 icon buttons, icon 14, centred between clock and weather, shrink when crowded | words (size 11, or 10 in capitals), 28 high, right-aligned |
| Button corners | 22 (round) | 4 |
| Rows | soft panel (ink `14`), corners 14, padding 10,8,12,8 | transparent under a 1 px hairline (ink `26`), corners 0, padding 2,9,4,9 |
| Pills | ink `2E`, corners 13, no outline | transparent, ink `4D` outline, corners 3 |
| Greeting | shown | hidden |
| Settings page | cards, coloured icon tiles, subtitle | plain list between lines, no icons, no subtitle |
| Icon tile (where still shown) | coloured, white glyph, corners 27 % of size | outline, dim glyph, corners 3 |
| Switch | 40×24 pill | 32×18 outline |
| Closed notification badge | 170 wide, app logos | 110 wide, count only |
| Covers | corners 5 (closed), 12 (open) | 3, 4 |
| Reminder/note/rain colours | orange `FF9F0A`, yellow `FFD60A`, blue `64D2FF` | dim ink |
| Text fields in the notch | ink `14`, corners 12 | transparent, corners 3 |

  Capitals apply to page titles and to the words in the tool row only.
- **Edge cases:** Layout and corners are independent: Dot Matrix is instrument with 16 px window corners. Every visual change must work in both layouts.
- **Platform:** both.
- **Acceptance:** Given Blueprint, then the tool row shows words in capitals and there is no greeting. Given Matcha, then icons and a greeting.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-009`; P2C C216, C217

### DSN-010 Notch edge and glow
- **Behaviour:** A design with an edge draws it along the outline of the notch, inside the shape, over fill and cover. With *glow* it also shines inward in the same colour (blur 10).
- **Edge cases:** The line follows shoulders and corners in every frame while the notch moves.
- **Platform:** both.
- **Acceptance:** Given Neon, when the notch opens, then a 1.5 px magenta line follows the whole outline during the motion.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-010`

### DSN-011 Parts that must follow the design
- **Behaviour:** All colours come from the design, except those that carry a meaning. Menus, tooltips, the borders of text fields in the notch, their focus ring (accent) and the tile for a missing cover use the design's colours. Fixed on purpose: green, red and gold status colours (DSN-005), the usage ring's green `00FF88`, yellow `F2FF00` (from 50 %) and red `FF3F00` (from 70 %), battery colours (DSN-036), brand marks (DSN-038), the blue update badge, the timer and microphone orange `FF9F0A`, the green `30D158` and red `FF453A` of calls and devices, the four fixed colours of the large clock (TLA-011).
- **Edge cases:** Fixed colours must stand out on light and dark designs; the empty part of the usage ring is therefore ink with alpha, not dark grey. Exact colours and shapes: *Drawing measures*.
- **Platform:** both.
- **Acceptance:** Given Paper, when the notch is right-clicked, then the menu is light with dark text. Given Paper, then the border of an empty text field in the notch is visible, and orange when focused.
- **Old behaviour:** Menus and tooltips were dark with white text in every design (`F7202022`, border `2EFFFFFF`, corners 10 and 6). Text fields in the notch had a white border (`1FFFFFFF`), nearly invisible in light designs, and a blue ring (`990A84FF`; instrument `CCF2F2F2`). The missing cover was `262628`, the ring's empty part `303030`.
- **Status:** `keep, fix` (menus, tooltips, field borders, focus ring, missing cover and ring track follow the design)
- **Source:** `analysis/designs.md DSN-011`; `AGENTS.md` of the old repo ("never a fixed white or black"); ring: AI-011

### DSN-012 Prism Glass artwork
- **Behaviour:** `liquid` has a polished glass rim with a faint rainbow fringe on notch, tool tray, Holm window and sidebar. A white highlight on the notch's rim follows the pointer from side to side and vanishes when it leaves. Knobs of sliders and switches are clear lenses that magnify the coloured track beneath. In the open notch the tools sit in a glass tray. Rows and buttons are rounder.
- **Edge cases:** The rim grows with the height of the notch (2 to 6 px); layers, colours and lens: *Drawing measures*. Dim and faint text use the design's opaque colours, so they stay readable over any desktop. The tile in the picker shows a still rim.
- **Platform:** both.
- **Acceptance:** Given Prism Glass, when the pointer moves along the open notch, then a highlight follows it on the rim and is gone when it leaves. Given a slider at half, then its lens shows the track enlarged.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-012`; P2C C230, C243

### DSN-013 Frutiger Aero artwork
- **Behaviour:** `aero` shows a sky with sunlight at the top right, two green hills and glass bubbles (4 in the notch, 5 in the sidebar). Cards, selected rows, buttons, icon tiles and the notch's tool buttons are glossy.
- **Edge cases:** Hills and bubbles fade in while the notch grows from 44 to 86 px high, so the closed notch shows only sky and sun. Bubbles shrink on small surfaces. Outlines, places and gradients: *Drawing measures*.
- **Platform:** both.
- **Acceptance:** Given Frutiger Aero, when the notch is closed, then no hills or bubbles show; when it is open, then both.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-013`; P2C C227

### DSN-014 Dot Matrix artwork
- **Behaviour:** `dotmatrix` writes the closed clock, the open clock, the large clock with seconds, the temperature and the page titles of the Holm window in letters of 5×7 dots. A fine grid of dots lies on notch and sidebar.
- **Edge cases:** There are dots for `0-9 A-Z : . , - + / % ° ! ? ' ( ) ·`; small letters become capitals, long dashes `-`, special spaces a space. If one character has no dots, the whole text appears in the design's normal font. Digits are all equally wide, so the clock does not jitter. The light, bold and mono styles of the large clock make no difference to dots. Dots of every letter and all sizes: *Drawing measures*.
- **Platform:** both.
- **Acceptance:** Given Dot Matrix, then `09:41` shows in dots and the digits stay in place when the minute changes. Given a page title with `Ü`, then all of it shows in the normal font.
- **Status:** `decide` (titles with accented letters)
- **Source:** `analysis/designs.md DSN-014`; P2C C234

### DSN-015 Surface details of Blueprint, Margin Notes and Command Deck
- **Behaviour:** On notch, sidebar and picker tile: `blueprint` has a drafting grid (32 px with finer 8 px lines), `marginnotes` two thin vertical lines in the accent colour near the left, `commanddeck` a small `>` with a steady block cursor at the top right.
- **Edge cases:** Nothing is drawn on surfaces under 20 px wide or 12 px high. Measures: *Drawing measures*.
- **Platform:** both.
- **Acceptance:** Given Margin Notes, then two terracotta lines run down the left of the open notch. Given Command Deck, then the cursor does not blink.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-015`; P2C C242

### DSN-016 Verity moves in
- **Behaviour:** Verity is a yellow ball with two eyes and a smile who lives in the notch. Settings › General › "Verity" (`ShowVerity`, default off) lets her in. "Verity in the closed notch" (`VerityInClosedNotch`, default off) also shows her small there. The first time she is switched on unlocks the achievement `verity`. She arrives fed if she never had a meal; switched on again later, she keeps the time of her last one.
- **Edge cases:** The old settings member `Verity`, which former versions saved as on for everybody, is ignored. The second switch alone shows nothing. Both switches travel with the account, her last meal does not.
- **Platform:** both.
- **Acceptance:** Given `{"Verity":true}`, then she does not appear. Given she is switched on, off and on again, then the achievement unlocked once.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-016`; P2C C262, C276; P2T S-009, S-010; `VerityTests.She_waits_until_switched_on_even_with_the_old_setting_saved`, `VerityTests.Finding_her_unlocks_one_achievement_once`

### DSN-017 Verity's moods
- **Behaviour:** She has one mood at a time; the first that fits wins (local time): *Happy* for 2.5 s after a pet; *Dancing* while music plays; *Asleep* from 23:00 to 6:59; *Hungry* 8 h or more after her last treat; else *Awake*. From 21:00 to 22:59 she also yawns.
- **Edge cases:** A pet dated in the future (clock set back) does not count. If she was never fed, she is not hungry. The mood follows within a minute.
- **Platform:** both.
- **Acceptance:** 23:30 with music: dancing; 23:30 and 6:59 without: asleep; 7:00: awake; noon, fed 8 h ago: hungry; 21:30: yawns, noon: does not.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-017`; P2T S-011, T-001, N-004; `VerityTests.She_is_awake_by_day_and_asleep_at_night`, `VerityTests.Music_wakes_her_to_dance_and_a_pet_beats_everything_for_a_moment`, `VerityTests.Without_a_treat_for_hours_she_is_hungry_but_sleep_and_music_come_first`

### DSN-018 Verity's face
- **Behaviour:** A yellow ball (from the middle outward `F7E35A`, `F0D52E` at .62, `D4A915`) with a soft shine at the top left, two tall dark eyes (`15120A`) and one wide smile. By state:

| State | Look |
|---|---|
| Awake, Dancing | blinks for 140 ms every 2.5–6.5 s (first after 1.5–4.5 s) |
| Asleep | eyes closed, small "z" (only at 24 px or larger) |
| Hungry | small pout |
| Eating | mouth opens and shuts, 3 half-waves a second |
| Petted | three hearts (`FF375F`) rise for 1.4 s (24 px or larger); the face stays the same |
| Cue *Surprised* | round eyes, "o" mouth |
| Cue *Cheer* | `^ ^` eyes, open smile, hearts |
| Cue *Yawn* | eyes closed, mouth opens wide and closes |

  Surprise, cheer and yawn last 1.6 s. In the evening she yawns first after 8 to 28 s, then every 25 to 55 s. Her eyes turn toward the pointer or toward where she is going, by at most 10 % of her radius.
- **Edge cases:** She yawns only while awake or hungry, and blinks by herself only while awake or dancing. Proportions of the face: *Drawing measures*. Hearts and "z" need a size of 24 px or more, so they do not show in the closed notch. At that size, or with the hat, the ball fills 82 % of her box, else all of it. Animations off: she still blinks, changes her face and yawns, but does not move from her place.
- **Platform:** both.
- **Acceptance:** Given she is asleep in the open notch, then her eyes are closed, a "z" shows and she does not blink. Given the notch is closed and she does not show there, then nothing is redrawn for her.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-018`; P2S I051; P2T T-030, N-003

### DSN-019 Verity in the closed notch
- **Behaviour:** With both switches on she stands 16 px big beside the time or the music, and the notch is 24 px wider. To music she hops twice a second; awake she hops first after 3 to 9 s, then every 5 to 13 s.
- **Edge cases:** She takes no clicks here. Beside the time she is the last item on the right; beside the music she stands left of the badge and the equaliser. 8 px between her and them. She is not in the slim notch, nor while a timer, a call, the volume or another message shows.
- **Platform:** both.
- **Acceptance:** Given both switches on and an idle closed notch, then it is 24 px wider than without her. Given a timer runs, then she is not there and the width is the usual one.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-019`; P2T S-010, T-030

### DSN-020 Verity roams the open notch
- **Behaviour:** 30 px big, she moves along the tool row where no control stands. While the player shows she sits on a small seat (44 px) beside the song title. She rests 1.2 to 4 s, then hops: sometimes a somersault on the spot (15 %), otherwise half the time toward the pointer if it is over the notch, else to a random spot at least 34 px away. A hop takes 0.42 s and covers 34 px at most. To music she bounces on the spot, asleep she stays put.
- **Edge cases:** She keeps 4 px from every control and leaves out gaps narrower than she is; if there is no gap, the whole row is hers. If the layout changes under her, she stands in the nearest gap at once. On a stretch too short for a hop she stays put instead of twitching. In the tool row she rises 16 px at most. Animations off: she sits still. Heights and timing of her motions: *Drawing measures*.
- **Platform:** both.
- **Acceptance:**
  - Given controls from 100 to 380 in a row of 480, then after 2 s her middle is always at 85 or less, or 395 or more, and she is never higher than 16, wherever the pointer is.
  - Given a free row of 480 and two minutes, then she stays inside, covers more than 150 px and hops higher than 10.
  - Given a 44 px seat, then she never moves sideways. Given the row shrinks to 100, then she is inside it.
  - Given 20 s of real layout, with and without music, then after the first 3 s she never overlaps another control.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-020`; P2F-006; P2C C276; P2T S-002, T-037, N-005; `VerityTests.Roaming_she_gets_around_but_never_leaves_her_floor`, `.Beside_buttons_she_keeps_to_her_free_stretch`, `.A_new_toolbar_layout_places_her_on_the_free_stretch_immediately`, `.On_a_seat_too_short_to_hop_she_stays_put_instead_of_twitching`, `.To_music_she_bounces_on_the_spot`, `.Asleep_she_stays_put_and_a_pet_makes_her_leap`, `.A_narrower_notch_keeps_her_inside`

### DSN-021 Petting, throwing and feeding Verity
- **Behaviour:** In the open notch, pointing at her shows "Verity: click to pet her, drag to throw her, right-click to feed her". *Click*: hearts, a leap, happy for 2.5 s. *Drag* (4 px or more): she dangles from the pointer; let go, she flies at its speed, rolls, bounces off sides and floor and lands upright (speed at most 900 px/s sideways and 600 up or down, gravity 900 px/s², bounce 0.6 at the sides, 0.45 on the floor while faster than 150 px/s). *Right-click*: a menu "Feed Verity" / "Pet Verity"; the notch stays open while it shows. Feeding drops a 9 px chocolate-chip cookie 20 to 50 px beside her, toward the middle; she hops over, chews for 1.6 s while it shrinks, and cheers. Then `VerityFedAt` is saved.
- **Edge cases:** Resting more than 80 ms before letting go drops her instead of throwing, and so does losing the pointer. She does not leap while held, flying or eating. If she lands on controls, she leaves them with normal hops, even asleep; she never jumps to the free stretch in one frame. One cookie at a time; it comes before dancing and sleep. Animations off: she eats at once. Colours and fine measures: *Drawing measures*.
- **Platform:** both.
- **Acceptance:**
  - Given she is hungry, when fed, then she eats once within 8 s, `VerityFedAt` is now, and she is no longer hungry.
  - Given she is dropped on the controls, then within 5 s she stands in a free stretch, upright, having moved at most 6 px per frame (at 30 frames a second).
  - Given she is thrown at 900 px/s, then she never leaves the row and ends still and upright.
  - Given the pointer rests on her, then the hint shows in the user's language.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-021`; P2S-018, T244, T288, I049, I050; `P2X` (sentence for DSN-021); P2C C276; P2T S-011; `VerityTests.Put_down_on_the_buttons_she_hops_off_them`, `.Thrown_onto_the_buttons_she_hops_off_them_instead_of_jumping_there`, `.Thrown_she_flies_bounces_stays_on_her_floor_and_lands_upright`, `.A_treat_falls_she_hops_over_and_eats_it`

### DSN-022 Verity reacts to events
- **Behaviour:** She is surprised by a new message and by the volume rising to 90 % or more from below, and she cheers when an achievement unlocks. With animations on she also hops.
- **Edge cases:** Messages silenced by quiet hours or by *Mute pop-outs* do not surprise her, nor do notifications of apps that are not messengers. Muted counts as volume 0; the first volume read after the start does nothing. She cheers even if achievement pop-ups are off.
- **Platform:** both.
- **Acceptance:** Given volume 80 %, when it goes to 95 %, then she is surprised once; from 95 to 100 % nothing happens. Given pop-outs are muted, when a message arrives, then she stays calm.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-022`; P2T N-003

### DSN-023 Greeting over the clock
- **Behaviour:** In the classic layout a greeting stands above the open clock: "Good morning" from 5:00, "Good afternoon" from 12:00, "Good evening" from 18:00, "Hello, night owl" from 23:00, in the user's language. By day it adds the first name from the profile: "Good morning, Anna".
- **Edge cases:** The first name is the first word of the profile name, 1 to 20 letters, `-` or `'`; otherwise there is no name. With no profile name there is none either (the computer's user name is not used). It is 12 px semibold. It takes the left colour of the sky (DSN-024) mixed 55 % toward white; without a sky it is ink `A6`, so it stays readable on light designs.
- **Platform:** both.
- **Acceptance:** 9:00 and "Anna Maria": "Good morning, Anna"; "X_1": "Good morning"; 23:30: "Hello, night owl". Given Paper, then the greeting is in the dim ink colour.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-023`; P2C C170; P2S T305

### DSN-024 Sky behind the idle open notch
- **Behaviour:** `SkyColors` (default on; switch "Sky colours" on the weather page) shows two soft glows at the top of the open notch while no song is there, and 16 small stars on clear nights. It fades in within about half a second and out in 160 ms. It is a still picture and costs nothing while it stands. Only wash designs have a sky.

| Condition (first match) | Left | Right | Stars |
|---|---|---|---|
| Rain, drizzle, thunder; day | 3E6EB8 | 5A7FA8 | no |
| same; night | 263A78 | 3A4E80 | no |
| Snow | 8FBCF5 | C9DDF7 | at night |
| Fog | 707C8C | 8A929C | no |
| Night | 3A3FC8 | 6A3CB0 | yes, unless cloudy |
| Dawn (day, before 9) | FF8A5C | E85C9A | no |
| Dusk (day, from 17) | FF7A2F | B0368E | no |
| Day, cloudy | 5580C0 | 7D93B0 | no |
| Day | 2F86FF | B89632 | no |

  Day and night come from the weather if known, else 7:00 to 18:59 is day. The left glow is centred near the top left (strength .46), the right one near the top right (.30).
- **Edge cases:** Weather off or unknown: the clock decides. A paused song counts as a song; with *Media controls* off the sky shows even if music plays. Animations off: no fade. The stars are the same every night; their places were worked out again from the old rule and need a reference picture. Only the weather "cloudy" counts as cloudy, "partly cloudy" does not. Size, glow and star places: *Drawing measures*. In designs without a sky the switch is shown disabled with the reason.
- **Platform:** both.
- **Acceptance:**
  - Given Classic, no song, 22:00 and clear, then violet-blue glows and 16 stars show; when a song starts, then the sky fades and the cover shows.
  - Given a clear sunny day, then the right glow is gold.
  - Given Instrument, then "Sky colours" cannot be switched and says why.
- **Old behaviour:** In the 22 designs without wash the switch did nothing and did not say so.
- **Status:** `keep, fix` (the switch says where it has no effect)
- **Source:** `analysis/designs.md DSN-024` (geometry and star list); P2C C170, C176, C196; P2T S-075, S-017; no old test covers the sky

### DSN-025 Winter effects: when they run
- **Behaviour:** The page Settings › Winter has 16 switches, all on by default, for any design. Fifteen are kept in `WinterFeatures`, the hat on Holm's logo in `WinterSidebarHat`. All run in December, local time. In the first minute of 1 January only countdown and sparkle run, then nothing. The page says that the effects show in December.
- **Edge cases:** A change shows at once. Unknown bits are ignored, also the value 16 of an early test build. The date is checked every minute, twice a second while the notch is open. The settings stay on this computer.
- **Platform:** both.
- **Acceptance:**
  - 30 November 23:59:59: none. 1 December: every effect that is switched on. 1 January 00:00:05: countdown and sparkle, no snow. 00:00:30: countdown only. 00:01:00: none.
  - Given `{"WinterMode":1,"WinterFeatures":50}`, then snow along the bottom and Verity's hat are on, all others off, except the logo's hat (default on).
  - Given each switch in turn is switched off in December, then only its effect disappears, in the notch and in the Holm window.
- **Old behaviour:** The page said "Choose winter effects for any design." and nothing about December, so for eleven months the switches seemed broken.
- **Status:** `keep, fix` (the page says when the effects run)
- **Source:** `analysis/designs.md DSN-025` and its *Compatibility contract* 4 (bit values); page: HUB-014; P2C C314, C315; P2F-006; P2T S-003, S-004, N-027; `WinterTests.SettingsWithoutWinterFieldsUseTheDefaults`, `.TheDesignAndItsIndividualChoicesRoundTrip`, `.PreviousTestBuildSettingsKeepWinterToggles`, `.DecemberHonorsTheIndividualSwitches`, `.NewYearEffectsEndAfterTheFirstMinute`

### DSN-026 Snow, snow edge, string lights
- **Behaviour:** Behind the controls of the open notch and of the Holm window: *Falling snow* (up to 44 flakes, some of them crystals, drifting slowly); *Snow along the bottom* (a thin white edge); *Warm string lights* (a sagging strand of steady amber bulbs, across the whole notch, two short strands in the window). *Match local weather* sets the amount: snowing or unknown 44 flakes, cloudy or fog 19, anything else 11; switched off always 44.
- **Edge cases:** Also over the cover while music plays. Animations off: the same picture, still. Nothing in the closed notch, behind a fullscreen app, or in a minimised or closed window; nothing is redrawn then. Colours differ for light and dark designs. Weather off counts as unknown. Measures and colours: *Drawing measures*.
- **Platform:** both.
- **Acceptance:**
  - Given December, defaults and cloudy weather, when the notch opens, then 19 flakes, snow edge and lights show; snow off leaves edge and lights.
  - Given animations off, then two pictures taken a second apart are equal. Given the Holm window is closed, then its decoration stops.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-026`; P2F-006; P2C C314; P2T T-037, N-026; `WinterTests.WeatherMatchingUsesTheExistingConditionsAndHasAnOfflineFallback`

### DSN-027 Winter village and New Year countdown
- **Behaviour:** *Winter village*: a row of six tiny lit houses under the clock, also in the large clock. *New Year's countdown*: on 31 December "New Year in HH:MM:SS" until local midnight, in the first minute of 1 January "Happy New Year!".
- **Edge cases:** Seconds are rounded up. The digits do not jitter. The open notch changes its size when either appears or goes. Order under the greeting: clock, date, countdown, village. Measures: *Drawing measures*.
- **Platform:** both.
- **Acceptance:** 31 December 23:59:12: "New Year in 00:00:48". 1 January 00:00:10: "Happy New Year!". 00:01:00: gone, and the notch fits again.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-027`; P2S T258; P2C C319

### DSN-028 Midnight sparkle and Christmas Eve sleigh
- **Behaviour:** *Midnight sparkle*: eight twinkling stars at the sides of the open notch in the first 10 s of 1 January. *Christmas Eve sleigh*: the first time the notch is opened on 24 December a sleigh with presents crosses the top in 6 s; the day is saved in `WinterSleighSeen`.
- **Edge cases:** Closing the notch ends the sleigh; it does not come back that day. Animations off: the stars stand still, and so does the sleigh for its 6 s. Outlines and places: *Drawing measures*.
- **Platform:** both.
- **Acceptance:** Given 24 December, when the notch is opened, closed and opened again, then the sleigh runs once. Given 1 January 00:00:03, then sparkle and no snow.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-028`; P2F-006; P2C C319; P2T S-005

### DSN-029 Winter touches on music, transfers and timers
- **Behaviour:** *Winter music colors*: equaliser, seek bar, lit shuffle and repeat, and in wash designs the lyrics card, take an icy colour (35 % cover, 65 % ice: `C5E9F7` on dark designs, `286783` on light ones). *Frosted progress bar*: a thin rim of frost on the seek bar. *Beam transfer ribbon*: the progress bar of a Beam transfer becomes a red ribbon. *Timer candle*: a small candle replaces the timer icon and stands beside a Focumon focus session.
- **Edge cases:** Without a cover the colour is plain ice. The icy colour also applies in designs without wash. Only Beam transfers get the ribbon, no other progress bar; without it the bar is in the accent colour. Measures: *Drawing measures*. Focumon breaks have no candle.
- **Platform:** both.
- **Acceptance:** Given December, when a file is beamed, then the bar is a ribbon; on 1 January it is in the accent colour (blue in Classic). Given a Focumon focus session in December, then a candle shows.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-029`; P2F-006; P2C C319; exact mix: MED-007

### DSN-030 Santa hats
- **Behaviour:** *Santa hat* (`WinterSidebarHat`) puts a red hat on the Holm logo in the window's sidebar, *Verity's Santa hat* one on Verity wherever she shows.
- **Edge cases:** The two are independent. Verity is drawn a little smaller under the hat, and it turns with her somersault. Outline, colours and places: *Drawing measures*.
- **Platform:** both.
- **Acceptance:** Given December, when the logo's hat is switched off, then Verity keeps hers, and the other way round.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-030`; P2F-006; P2T S-003

### DSN-031 Verity's paw prints and snowball
- **Behaviour:** *Paw prints*: walking in the open notch she leaves a small print every 8 px, 6 at most, each fading in 1.6 s. *Snowball*: petting her makes her toss a small snowball up to 64 px (or half the row) toward the side with more room, in 0.75 s.
- **Edge cases:** Measures: *Drawing measures*. Neither with animations off, while she is held, or after the notch has closed.
- **Platform:** both.
- **Acceptance:** Given December and animations on, when she is petted, then one snowball flies; with animations off none.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-031`

### DSN-032 Jelly ("shi lwk jelly")
- **Behaviour:** A joke switch (`Jelly`, default off) that makes every bouncy motion wobble far too long. It appears on Settings › General only after the word `jelly` is typed on that page; once jelly is on, the switch always shows, so it can be switched off. With it on, a click on an empty part of the open notch makes it jiggle, dragging the notch makes it lean, and the Holm window wobbles on clicks, page changes, *Apply* and when it is moved.
- **Edge cases:** It overrides the bounce level. It works by damping 0.15 (0.25 for timed curves) and a 1.6 times slower response; motions without a bounce (damping 1 or more) stay calm. The notch leans by 18 px at most, the window by 9° and 15 % squash. Nothing wobbles with animations off, and the window not while it asks a question. The wobbling window is never cut off. Letters typed into a text field, or with Ctrl, Alt or Win, do not count; any other key starts the word again. The setting stays on this computer.
- **Platform:** both.
- **Acceptance:**
  - Given jelly on, when a motion goes from 0 to 100 (response 0.36 s, damping 0.64), then it passes 150 and rests within 10 s.
  - Given jelly on, when an empty part of the open notch is clicked, then it wobbles and ends at the same size.
  - Given jelly on, when the settings are opened anew, then the switch is visible. Given jelly off, then it is hidden until `jelly` is typed.
- **Old behaviour:** The switch was hidden again in every new window even while jelly was on; *Reset* could switch it off unseen. Its label is English in every language.
- **Status:** `decide` (keep the joke or not; if kept, fixed: the switch shows while jelly is on)
- **Source:** `analysis/designs.md DSN-032`; OVL-020, HUB-012; P2C C228; P2S I004, I068, I070; P2T S-008; `JellyTests.Jelly_wobbles_far_past_the_target_and_still_comes_to_rest`, `JellyTests.Jelly_is_off_by_default`

### DSN-033 Buttons, rows and pills in the notch
- **Behaviour:** Three flat forms. *Button*: see-through, ink `1F` under the pointer, ink `33` pressed, its content shrinks to 86 % while pressed. *Row*: ink `14` at rest, `24` under the pointer, `33` pressed; its content shrinks to 98 %; in the instrument layout a hairline on top instead of a surface, ink `0D` under the pointer, `1A` pressed. *Pill*: 26 px high, at least 54 wide, 82 % opacity under the pointer, shrinks to 94 % while pressed. They act when the left button is let go inside them.
- **Edge cases:** Letting go outside cancels. The button of the tool page that is open stays lit (ink `29`; Frutiger Aero: the glossy selected surface). Pill text is 12 px semibold with 12 px room at the sides. Disabled content is at 30 %. Every control has a name for screen readers (its label, else its tooltip) and says that it is a button.
- **Platform:** both.
- **Acceptance:** Given a button, when it is pressed and the pointer is let go outside, then nothing happens. Given a screen reader at the play button, then it says "Play" or "Pause", in the user's language.
- **Old behaviour:** Icon-only buttons had just a tooltip and no name for screen readers, although 1.12.5 had promised names for 21 of them. None can be reached by keyboard.
- **Status:** `keep, fix` (names for screen readers; keyboard: OVL-051)
- **Source:** `analysis/designs.md DSN-033`; P2S-012, I106; P2C-006

### DSN-034 Slider and progress bar
- **Behaviour:** A rounded bar 4 px thick, 7 px while pointed at or dragged, in a control 16 px high and normally 100 wide. The empty part is ink `38`, the filled part ink or the colour of its use. Pressing anywhere jumps there, dragging follows, and the final value is set on letting go: volume changes during the drag, a seek happens at the end. The same bar without interaction shows progress.
- **Edge cases:** Leaving the bar during a drag does not end it. If the drag is interrupted, the last value counts. Empty shows no fill; otherwise the fill is at least as long as it is thick. Prism Glass has a lens as knob (measures: *Drawing measures*); winter adds frost or a ribbon (DSN-029). It tells screen readers its name and value.
- **Platform:** both.
- **Acceptance:** Given a slider of 100 px, when it is pressed at 25 and dragged to 60, then values are reported on the way and 0.60 once at the end. Given a screen reader at the volume, then it says "Volume" and the percentage.
- **Old behaviour:** No name or value for screen readers; no mouse wheel and no keyboard.
- **Status:** `keep, fix` (name and value for screen readers)
- **Source:** `analysis/designs.md DSN-034`; P2S-012, I105

### DSN-035 Switch
- **Behaviour:** Classic: a 40×24 pill with a white round knob (20 px); off ink `40`, on the toggle colour. Instrument: a 32×18 outline (1.5 px) with a square 11 px knob, both `5C5E63` when off and the toggle colour when on. Prism Glass: a 34×11 rail with a 23×21 lens. Frutiger Aero: glossy with a rim, off `5584A0`. It slides in 240 ms with a small overshoot. The whole settings row can be clicked; with the keyboard it takes focus and reacts to Space and Enter.
- **Edge cases:** Animations off: it changes at once. The knob is white; only if white has a contrast under 1.3 to the toggle colour it is `0B0B0C`. All built-in designs and the eight accent dots therefore keep the white knob of 2.10.1. Fine measures: *Drawing measures*. Focus is visible. It tells screen readers its name and whether it is on.
- **Platform:** both.
- **Acceptance:** Given a focused row, when Space is pressed, then the switch flips. Given a screen reader at "Animations", then it says the name and "on" or "off". Given the accent `FFFFFF` in Classic, then the knob of a switch that is on can be seen.
- **Old behaviour:** Screen readers got the name but not the state (read from the code, not tried). The knob was white on every colour, so on a white or very light accent it disappeared.
- **Status:** `keep, fix` (state for screen readers, knob always visible)
- **Source:** `analysis/designs.md DSN-035`; P2S-012; staged switches: HUB-006

### DSN-036 Battery symbol
- **Behaviour:** A 25×12 battery filled by its percentage: outline 21×11 with corners 3.2 in ink `73`, a 1.8×4 tip, a fill up to 18 px long. Charging: green `30D158` with a white bolt outlined in black. Not charging at 20 % or less: red `FF453A`. Else ink.
- **Edge cases:** Charging wins over low. The fill is 8 px high, 2 px inside the outline, corners 1.6. The fill is never shorter than 2 px; the percentage is kept within 0 to 100.
- **Platform:** both; whether there is a battery: NTF-023.
- **Acceptance:** 20 %: red; 21 %: ink; 5 % while charging: green with a bolt.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-036`

### DSN-037 Equaliser and volume bar
- **Behaviour:** Four small bars (3×14 px, growing from the middle) in the closed notch move with the sound while music plays; without the setting `ReactiveEqualizer`, or if the sound cannot be read, they bounce by themselves. The volume bar shows a speaker in four steps (muted or under 0.5 %, under 34 %, under 67 %, louder), a bar and the percentage or "Muted".
- **Edge cases:** Animations off: the four bars stand still at 45, 85, 60 and 75 % of their height. They move only while they can be seen and the notch is at rest.
- **Platform:** both.
- **Acceptance:** Given animations off, then the bars do not move. Given 0 %, then the crossed-out speaker. Given muted, then the text "Muted".
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-037`; MED-008 (exact motion), MED-013

### DSN-038 Weather, AI and brand marks
- **Behaviour:** Symbols that do not come from the icon font. *Weather*: line icons (16×16, line 1.3 px) for clear, partly cloudy (both by day and night), cloudy, fog, drizzle, rain, snow and thunder, all in the ink colour (dim beside the idle clock). *AI tools*: Claude's spark, OpenAI's knot for Codex, Antigravity's mark and a plain cube with a filled top for Cursor in ink; "π" for Pi; Gemini and GitHub Copilot as pictures on a white rounded tile (corners 28 %, picture 76 % of its size), as are ChatGPT, Claude and Copilot on the AI button. *Media*: play, pause, next, previous. *Messengers*: white mark on a tile in the brand's colour. Also the usage ring and the update badge with its progress arc.
- **Edge cases:** The cube is deliberately not Cursor's logo. Outlines of the weather and media symbols and the update badge: *Drawing measures*. For brand marks a reference picture is needed, because the published sets change. An unknown AI tool shows "AI". A messenger without a mark shows the app's own icon, else a chat or mail symbol. Marks come from Simple Icons (CC0) and Lobe Icons (MIT); the licence files stay with the app.
- **Platform:** both.
- **Acceptance:** Given clear weather at night, then a moon; given snow at night, then the snow icon. Given Cursor in a light and in a dark design, then the cube is readable in both.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-038`; DLT-006; TLB-002, AI-016, NTF-003

### DSN-039 Fonts and text
- **Behaviour:** `sans` is Inter, `plex` IBM Plex Mono, `spectral` Spectral; all three come with Holm. `mono` is the first installed of Cascadia Mono, Consolas, Menlo, DejaVu Sans Mono, Liberation Mono; `serif` the first of Georgia, Cambria, DejaVu Serif, Liberation Serif. One-time codes always use IBM Plex Mono. Text is smoothed in grey, without coloured fringes, on both systems.
- **Edge cases:** Paper, Terminal, Dot Matrix, Hardware and Pocket use system fonts and so look different on Windows and Linux. Characters a font lacks (emoji, Cyrillic, Chinese) come from a system font; which one was not specified, but no empty boxes may show where the system has the character. The fonts' licence files (OFL) stay with the app.
- **Platform:** both.
- **Acceptance:** Given Blueprint on a computer without IBM Plex Mono, then text is still in Plex. Given a chat name with an emoji and Cyrillic letters, then all of it is readable.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-039`

### DSN-040 Icon font
- **Behaviour:** Symbols come from one font shipped with Holm ("Holm Icons", from Fluent System Icons, MIT) and look the same on both systems. 91 symbols, 86 in use:

| Code | Fluent symbol | Meaning | In use |
|---|---|---|---|
| E701 | Wifi1Regular | Wifi | yes |
| E702 | BluetoothRegular | Bluetooth | yes |
| E706 | WeatherSunnyRegular | Brightness | yes |
| E708 | WeatherMoonRegular | QuietHours | yes |
| E70B | NoteRegular | QuickNote | yes |
| E710 | AddRegular | Add | yes |
| E711 | DismissRegular | Cancel | yes |
| E713 | SettingsRegular | Setting | yes |
| E714 | VideoRegular | Video | yes |
| E715 | MailRegular | Mail | yes |
| E716 | PeopleRegular | People | yes |
| E717 | CallRegular | Phone | yes |
| E718 | PinRegular | Pin | yes |
| E71B | LinkRegular | Link | no |
| E71D | AppsListRegular | AllApps | yes |
| E720 | MicRegular | Microphone | yes |
| E721 | SearchRegular | Search | yes |
| E722 | CameraRegular | Camera | yes |
| E724 | SendRegular | Send | yes |
| E72B | ArrowLeftRegular | Back | yes |
| E72D | ShareRegular | Share | yes |
| E72E | LockClosedRegular | Lock | yes |
| E734 | StarRegular | FavoriteStar | yes |
| E735 | StarFilled | FavoriteStarFill | yes |
| E73E | CheckmarkRegular | CheckMark | yes |
| E740 | FullScreenMaximizeRegular | FullScreen | yes |
| E74D | DeleteRegular | Delete | yes |
| E74F | SpeakerMuteRegular | Mute | yes |
| E765 | KeyboardRegular | KeyboardClassic | yes |
| E767 | Speaker2Regular | Volume | no |
| E768 | PlayRegular | Play | yes |
| E769 | PauseRegular | Pause | yes |
| E76C | ChevronRightRegular | ChevronRight | yes |
| E76E | EmojiRegular | Emoji2 | yes |
| E774 | GlobeRegular | Globe | yes |
| E77B | PersonRegular | Contact | yes |
| E77F | ClipboardPasteRegular | Paste | yes |
| E783 | ErrorCircleRegular | Error | yes |
| E785 | LockOpenRegular | Unlock | no |
| E787 | CalendarLtrRegular | Calendar | yes |
| E790 | ColorRegular | Color | yes |
| E7B3 | EyeRegular | RedEye | yes |
| E7B8 | BoxRegular | Package | yes |
| E7C2 | ArrowMoveRegular | Move (drag notch position) | yes |
| E7E7 | AlertBadgeRegular | notification banner | yes |
| E7E8 | PowerRegular | PowerButton | yes |
| E7F4 | DesktopRegular | TVMonitor | yes |
| E7F5 | Speaker2Regular | Speakers | yes |
| E7F6 | HeadphonesRegular | Headphone | yes |
| E7F8 | LaptopRegular | DeviceLaptopNoPic | yes |
| E7FC | XboxControllerRegular | Game | yes |
| E81D | LocationRegular | Location | yes |
| E823 | ClockRegular | Recent | yes |
| E88E | UsbStickRegular | USB | yes |
| E894 | DismissRegular | Clear | yes |
| E895 | ArrowSyncRegular | Sync | no |
| E896 | ArrowDownloadRegular | Download | yes |
| E8A5 | DocumentRegular | Document | yes |
| E8A9 | AppsListRegular | ViewAll | yes |
| E8B1 | ArrowShuffleRegular | Shuffle | yes |
| E8B7 | FolderRegular | Folder | yes |
| E8BD | ChatRegular | Message | yes |
| E8C8 | CopyRegular | Copy | yes |
| E8D2 | ScanTextRegular | text in a screenshot | yes |
| E8D6 | MusicNote2Regular | Audio | yes |
| E8D7 | KeyRegular | Permissions | yes |
| E8EA | PhoneRegular | CellPhone | yes |
| E8ED | ArrowRepeat1Regular | RepeatOne | yes |
| E8EE | ArrowRepeatAllRegular | RepeatAll | yes |
| E8EF | CalculatorRegular | Calculator | yes |
| E8F2 | ChatMultipleRegular | ChatBubbles | yes |
| E8F8 | EyeOffRegular | not shared | yes |
| E8FA | PersonAddRegular | AddFriend | yes |
| E916 | TimerRegular | Stopwatch | yes |
| E921 | SubtractRegular | ChromeMinimize (mini notch) | yes |
| E93E | LiveRegular | streaming | yes |
| E945 | FlashRegular | LightningBolt | yes |
| E95B | HeadsetRegular | Headset | yes |
| E962 | KeyboardMouseRegular | Mouse | yes |
| E993 | Speaker0Regular | Volume1 | yes |
| E994 | Speaker1Regular | Volume2 | yes |
| E995 | Speaker2Regular | Volume3 | yes |
| E9D9 | DataUsageRegular | Diagnostic / usage ring (AI usage) | no |
| EA3B | CircleFilled | filled circle (colour swatch) | yes |
| EA8F | AlertRegular | Ringer | yes |
| EB63 | GlobeProhibitedRegular | offline | yes |
| EC4F | MusicNote1Regular | MusicNote | yes |
| EC54 | MicOffRegular | MicOff | yes |
| EDA2 | HardDriveRegular | HardDrive | yes |
| EDC6 | PenRegular | PenWorkspace | yes |
| EF3C | EyedropperRegular | EyeDropper | yes |

- **Edge cases:** Achievements, messengers, Bluetooth devices and audio outputs name their symbol by these codes. A symbol that is missing in the font must stop the build, not show an empty box.
- **Platform:** both.
- **Acceptance:** Given every code the app uses, then the font has a symbol for it (checked automatically).
- **Old behaviour:** No test checked this; it was only a written rule.
- **Status:** `unnecessary?` (only the five unused symbols: nothing shows them; the font itself stays)
- **Source:** `analysis/designs.md DSN-040`; P2F (*Dead code*)

### DSN-041 Shared pieces of the Holm window
- **Behaviour:** All pages use the same pieces in the design's colours. *Button*: at least 32 px high, 12 px semibold text, 14 px room at the sides; the main one in the accent colour with readable text; 82 % opacity under the pointer, 40 % when disabled. *Text field* with a hint and an accent border when focused. *Icon tile*: 30 px, coloured, corners 27 % and symbol 47 % of its size. *Face*: a circle with the picture, or with initials (38 % of its size) in black or white, whichever is more readable. *Rank*: a small "Dev" (accent) or "Admin" (gold) pill beside the name and a ring in that colour around the face (a twentieth of its size, at least 2 px).
- **Edge cases:** Long names are cut, the rank pill stays visible. In the instrument layout icon tiles are outlines. Fine measures: *Drawing measures*.
- **Platform:** both.
- **Acceptance:** Given Neon, then a main button is cyan with near-black text. Given a face with a yellow colour, then its initials are black.
- **Status:** `keep`
- **Source:** `analysis/designs.md DSN-041`; P2C C273; initials and colour of a default face: P2F-001 (FRD-016); ranks: FRD-018

## Drawing measures
What a builder needs to draw the same picture as 2.10.1. Read from the drawing code. Colour stops are written `colour`@position from 0 to 1. Outlines are in SVG path notation (y downward). "Vertical" gradients run from top to bottom, "diagonal" ones from the top left to the bottom right.

**DSN-002 Tile.** Free space of 10 px to the right and below. Corners: the smaller of 12 and the design's corners. Background: the opaque panel colour, with the artwork of the design. The small notch has bottom corners 8 (classic layout) or 3 (instrument) and the design's edge, at most 2 px wide. Name 13 px semibold, 10 px from the side and 9 px from the bottom, cut if too long. Under it, 5 px away, the accent bar 18x4 with corners 2. Tiles not chosen have a 1 px border in their own window edge colour.

**DSN-011 Menus, tooltips, fields.**

| Part | Colour (new) | Shape (as in 2.10.1) |
|---|---|---|
| Menu | the opaque panel colour; Classic: `F7202022`, which is not its panel colour; border ink `2E`; pointed-at row and separator ink `24`; text ink | corners 10, border 1, padding 4; at least 210 wide; row padding 8,7,16,7, corners 6; text 13; tick 12 px in a column of 24; separator 1 px, 4 above and below, 8 at the sides; disabled 45 % |
| Tooltip | as the menu | corners 6, padding 8,4, text 12 |
| Text field in the notch | border ink `1F` (instrument layout `33`), focused: accent `99` (instrument `CC`) | DSN-009 |
| Missing cover | ink `26` | DSN-009 |
| Empty part of the usage ring | ink `30` | AI-011 |

**DSN-012 Prism Glass.** Rim of the notch: depth d = height x 0.05, kept within 2 to 6. Along the outline, clipped to the shape (so only the inner half of each line shows), in this order: shade, line 2d wide; inner lip 1.3; fringe 0.75; reflection 1.6. All diagonal:

| Layer | Stops |
|---|---|
| Shade | `22505C70`@0, `02505C70`@.27, `00505C70`@.64, `36505C70`@1 |
| Fringe | `AFBAECFF`@0, `107BC7E4`@.14, `007BC7E4`@.32, `00BBA6E1`@.73, `78ACA8D0`@.88, `EAFFF3E5`@1 |
| Reflection | `FFFFFFFF`@0, `DBFFFFFF`@.19, `245D7082`@.42, `0A4E5869`@.64, `CBDCE8F2`@.82, `FFFFFFFF`@1 |

- Window (corners 36), sidebar (24), tool tray (17) and the notch on the tile (7): shade 3 px wide lying 1.5 inside the border, fringe 1.8 at 1 inside, reflection 1 at 0.6 inside.
- Highlight under the pointer: a white line of 2.5 px on the rim, fading out over 18 % of the width to each side, slightly slanted.
- Sidebar, tray and buttons, vertical: `9CFBFDFF`@0, own colour@.10, own colour@.88, ink `0C`@.985, `7AFFFFFF`@1. Sidebar shadow: 4 px down, blur 15, `55000000`. Navigation rows have corners 18, buttons 16.
- Lens: a pill (corners half its height). Shadow 1 px down, blur 2, `50536776`; in it the track again, 1.25 times as wide and 1.65 times as high around the middle of the lens; over it, vertical, `BFFFFFFF`@0, `1CFFFFFF`@.28, `04FFFFFF`@.52, `18556675`@.80, `AFFFFFFF`@1; a 1 px rim in the reflection colours. On a slider it is 12 high (14 while pointed at or dragged) and 1.55 times as wide; on a switch 23x21, moving 14 px.
- Reference picture needed for the whole effect.

**DSN-013 Frutiger Aero.** Sun: an ellipse around 88 % / 7 % with radii of 31 % of the width and 54 % of the height, from the middle `FFFFFFFF`@0, `B9F9FFFF`@.25, `00F9FFFF`@1. Hills and bubbles in the notch have the opacity (height - 44) / 42, within 0 to 1; in the sidebar always 1. Hills are stretched from a 100x100 square onto the surface:

| Hill | Outline | Vertical gradient |
|---|---|---|
| Far | `M0,88 C28,96 58,91 77,76 C87,68 95,64 100,66 L100,100 L0,100 Z` | `C4F878`@0, `8FDB4B`@.36, `4EBC3C`@1 |
| Near | `M0,82 C23,83 26,99 56,94 C76,92 90,79 100,80 L100,100 L0,100 Z` | `E5FF91`@0, `A4E64C`@.26, `55BE3B`@1 |

- Bubbles as (x, y as parts of the surface, radius r in px, at most 17 % of the shorter side). Notch: (.75, .37, 29), (.92, .44, 12), (.65, .46, 7), (.94, .69, 6). Sidebar: (.76, .70, 36), (.89, .56, 14), (.44, .62, 9), (.25, .83, 17), (.65, .55, 5).
- A bubble: from the middle `08FFFFFF`@.37, `3A81F3FF`@.73, `C01D8ACC`@.93, `E0B6F9FF`@1; rim 0.9 px `B8FFFFFF`; outer ring 1 px `6545AEE8` at r + 0.8; glint: ellipse at (-.24r, -.54r) with radii .39r and .18r, `F4FFFFFF` to `22FFFFFF`; lower reflection at (.30r, .62r) with radii .25r and .09r, `8CD6FFFF`.
- Glossy surfaces, vertical:

| Surface | Stops |
|---|---|
| Panel | `F1FCFF`@0, panel@.56, `A5DFFF`@1 |
| Sidebar | `61C5FD`@0, `CBF8FF`@.29, sidebar@.52, `44C7EE`@1 |
| Card | `FFFFFF`@0, card@.48, `DBF1FC`@1 |
| Selected | `F9FFE3`@0, `DEF9AD`@.46, selected@.49, `9CDD57`@1 |
| Main button | accent +16 % white@0, +6 % white@.43, +18 % black@.46, accent@1 |
| Other buttons, tool buttons, cards in the notch | `FFFFFF`@0, `E1FAFF`@.43, `A9DEF7`@.46, `DAF8FF`@1; border 1 px in the window edge colour |
| Icon tile | its colour +22 % white@0, colour@.46, +22 % black@.48, colour@1; border `700B5276` |

- Tool icons are in full ink, icons on the notch's cards in the accent colour, text fields white.

**DSN-014 Dot Matrix.** Distance of the dots: font size x 0.74 / 7, at least 1.8 px; a dot's radius is 0.42 of it. One empty column between letters; a space is 3 columns; letters that are not digits lose their empty outer columns; the line is 9 rows high. Grid: a dot every 6 px, 1.1 px, ink `1A` on the notch and `14` on the sidebar; on the tile every 5 px, 1.2 px, ink `30`. The letters, seven rows from top to bottom, each a hex number whose five bits are the columns from left (10) to right (01):

| | | | |
|---|---|---|---|
| `0` 0E 11 13 15 19 11 0E | `1` 04 0C 04 04 04 04 0E | `2` 0E 11 01 02 04 08 1F | `3` 1F 02 04 02 01 11 0E |
| `4` 02 06 0A 12 1F 02 02 | `5` 1F 10 1E 01 01 11 0E | `6` 06 08 10 1E 11 11 0E | `7` 1F 01 02 04 08 08 08 |
| `8` 0E 11 11 0E 11 11 0E | `9` 0E 11 11 0F 01 02 0C | `A` 0E 11 11 1F 11 11 11 | `B` 1E 11 11 1E 11 11 1E |
| `C` 0E 11 10 10 10 11 0E | `D` 1E 11 11 11 11 11 1E | `E` 1F 10 10 1E 10 10 1F | `F` 1F 10 10 1E 10 10 10 |
| `G` 0E 11 10 17 11 11 0F | `H` 11 11 11 1F 11 11 11 | `I` 0E 04 04 04 04 04 0E | `J` 07 02 02 02 02 12 0C |
| `K` 11 12 14 18 14 12 11 | `L` 10 10 10 10 10 10 1F | `M` 11 1B 15 15 11 11 11 | `N` 11 11 19 15 13 11 11 |
| `O` 0E 11 11 11 11 11 0E | `P` 1E 11 11 1E 10 10 10 | `Q` 0E 11 11 11 15 12 0D | `R` 1E 11 11 1E 14 12 11 |
| `S` 0F 10 10 0E 01 01 1E | `T` 1F 04 04 04 04 04 04 | `U` 11 11 11 11 11 11 0E | `V` 11 11 11 11 11 0A 04 |
| `W` 11 11 11 15 15 15 0A | `X` 11 11 0A 04 0A 11 11 | `Y` 11 11 0A 04 04 04 04 | `Z` 1F 01 02 04 08 10 1F |
| `:` 00 00 04 00 04 00 00 | `.` 00 00 00 00 00 00 04 | `,` 00 00 00 00 00 04 08 | `-` 00 00 00 0E 00 00 00 |
| `+` 00 04 04 1F 04 04 00 | `/` 01 01 02 04 08 10 10 | `%` 19 19 02 04 08 13 13 | `°` 08 14 08 00 00 00 00 |
| `!` 04 04 04 04 04 00 04 | `?` 0E 11 01 02 04 00 04 | `'` 04 04 00 00 00 00 00 | `(` 02 04 08 08 08 04 02 |
| `)` 08 04 02 02 02 04 08 | `·` 00 00 00 04 00 00 00 |  |  |

**DSN-015 Surface details.**
- Blueprint: 1 px lines, ink `25` every 32 px and ink `0E` every 8 px.
- Margin Notes: two 1 px lines in accent `90`, 14.5 and 17.5 px from the left (tile: 5.5 and 8.5).
- Command Deck: in accent `90`, starting 15 px left of a line 14.5 px from the right edge (tile: 5.5): a `>` 3 px wide from y 4 to 10, and a block 6x2 at y 8, 6 px right of the start of the `>`.

**DSN-018 Verity's face.** r is the radius of the ball. Body gradient: centre at 45 % / 40 %, light from 40 % / 30 %. Shine: `55FFFAD0` fading out, around (-.3r, -.42r), radii .42r and .3r.
- Eyes: .24r left and right, .2r above the middle, radii .075r and .145r, at least .9 and 1.6 px. Surprised: radii .11r and .17r.
- Lines: 2.6 % of the ball's width, at least 1 px. Smile: corners .7r to each side and .14r below the middle, a curve whose control points lie at 74 % of that half width and .66r below the middle. Pout: .36r to each side.
- Yawning mouth: .17r wide, up to .28r high (radii). "o": radii .13r and .14r.
- "z": 20 % of her size, ink `99`. Hearts: 14 % of her size, up to .75r to the side, rising by 45 % of her size, one after another, fading.
- Reference picture needed for the mouths, `^ ^` eyes and hearts.

**DSN-019, DSN-020 Verity's motion.** Closed notch: a hop is 22 % of the ball high and lasts 0.5 s, to music 8 %. Open notch: she starts at the right end and only picks spots in her own free stretch; toward the pointer only if it is at least 17 px away; a hop is 13.5 px high; a somersault takes 0.8 s, one turn, 16 px high; to music she bounces 9 px high every 0.5 s; she breathes by 2.5 % every 2.6 s; she crouches by 16 % before a hop, stretches by 7 % in it and is squashed by 20 % on landing. Her gaze is fully turned when the pointer is 80 px away.

**DSN-021 Cookie and throw.** Cookie `D08A3E` with three chips `5A3418`; it falls from 46 px above and shrinks to 15 % before it is gone. Thrown, she bounces off the top with 0.3 and keeps 70 % of her sideways speed at each bounce on the floor.

**DSN-024 Sky.** A picture of 540x420 at the top centre, under the cover. Left glow: centre (120, -30), radii 330 and 250, strength .46. Right glow: centre (470, -20), radii 270 and 200, strength .30. Opacity from the middle outward 1@0, .45@.45, .12@.75, 0@1, times the strength. Fades in for 520 ms after a wait of 60 ms, out in 160 ms (cubic, slowing down). White stars as (x, y, radius, alpha 0 to 255): (213.95, 138.69, 1.013, 75), (205.89, 109.43, 0.580, 174), (434.91, 136.24, 0.864, 172), (243.51, 24.69, 1.167, 114), (416.34, 58.30, 1.157, 72), (388.56, 92.81, 0.672, 122), (215.27, 12.28, 1.217, 72), (260.55, 115.79, 1.090, 102), (83.78, 32.61, 0.611, 77), (427.84, 30.72, 0.929, 172), (451.92, 107.11, 0.637, 77), (316.92, 151.89, 1.053, 132), (428.73, 29.98, 0.706, 166), (369.42, 145.11, 0.968, 159), (364.23, 35.43, 1.016, 107), (377.42, 10.63, 0.882, 83). Reference picture needed for the stars.

**DSN-026 to DSN-031 Winter colours.**

| Name | Dark design | Light design |
|---|---|---|
| Warm | `FFC17A` (instrument layout `FFCB88`) | `A14A19` (instrument `9A4A16`) |
| Glow | `42FFBB6D` | `30C47120` |
| Ice | `C5E9F7` | `286783` |
| Cranberry | `ED777C` | `A02746` |
| Evergreen | `88CAA9` | `2B6D5A` |

**DSN-026 Snow and lights.**
- Flakes have a size s from .7 to 1.85 px and fall 14 to 33 px a second, swaying by 3 + 3s px to each side; 18 px at the sides stay free. Dots of radius s in ink `38` (s under 1.2) or `59`. Every sixth flake is a crystal: three crossed lines, arms 2.7 + .4s long, .85 px, ink `69`. Start places and speeds are not fixed by this text: reference picture needed.
- Snow edge: ink `B5`, on the bottom, outline stretched in width only from 100 to the surface: `M0,0 L0,-3 C5,-3 7,-5 12,-4 C16,-3 18,-2 22,-3 C28,-5 32,-5 38,-3 C44,-1 47,-2 52,-3 C58,-5 61,-4 67,-3 C73,-2 75,-5 81,-5 C86,-5 89,-2 93,-3 C96,-4 98,-4 100,-3 L100,0Z`.
- Lights: bulbs at y 7, hanging 3 px lower in the middle of a loop; a 1 px cord 2.5 px above them; a bulb has radii 1.6 and 1.8 or 2.2 in turn, its glow 4.5 and 5. Notch: 16 px in from each side, one loop per 84 px (rounded, at least one), 6 gaps each. Window: two strands of 40 px, 70 px in from the sides, 4 gaps each. Nothing on surfaces 36 px wide or less.

**DSN-027 Village and countdown.** 120x22 px, 3 px below the text above. Ground: 1 px ink `38`, 2 px above the bottom, x 1 to 119. Houses as (x, width, height): (4, 13, 7), (22, 16, 12), (42, 13, 9), (61, 16, 11), (83, 12, 7), (101, 14, 10). Walls ink `23`; roof two 1 px lines ink `90`, from 2 px outside and 1 px below the top of the wall to a ridge 5 px above it; two warm windows 2.5x3, starting at 25 % and 60 % of the width, 2 px below the top of the wall. Countdown: 11 px semibold ink, 4 px below the date.

**DSN-028 Sparkle and sleigh.**
- Star number i from 0 to 7: a cross; x is 16 + 4i from the left for even i, from the right for odd; y = 17 + (height - 28) x ((3i mod 8) / 8); arms 2.5 + 1.3 sin(4t + 1.7i), t in seconds, still 3.1; even ones warm, odd ones ink `69`.
- Sleigh: its x goes evenly from -40 to the width of the notch; y = 2 + 4 sin(pi x progress); still at 72 % of the width. Body cranberry `M4,7 C7,10 16,12 24,11 L27,5 L31,5 L29,13 C28,16 25,16 20,16 L10,16 C6,16 4,13 4,7Z`; runner, a warm 1 px line, `M5,17 C5,20 8,21 12,21 L29,21 C32,21 34,19 34,17 M12,16 L12,21 M24,16 L24,21`; presents with corners 1: evergreen 7x7 at (9, 4), warm 6x6 at (17, 6); a warm star with 2.5 px arms at (0, 10).

**DSN-029 Frost, ribbon, candle.** Frost: a 1 px line ink `87` on the top edge of the seek bar, 3 px in from both ends; only in the open player. Ribbon, vertical: dark designs `FFB58B`@0, `DA5D65`@.55, `A8425E`@1; light ones `C95C66`, `A63853`, `832F48`. Candle, 14x16: glow with radii 6 and 5 around (7, 6); warm flame `M7,0 C7,3 10,4 10,6 C10,10 4,10 4,6 C4,4 6,3 7,0Z`; ice body 5x6 at (4.5, 9), corners 1.

**DSN-030 Hat.** Drawn in 38x25, in this order: crown `M3,16 C5,12 8,7 14,4 C20,1 27,-0.5 32,3.6 C36,7 35,14 37,20 L32,21 C30,17 30,12 27,11 C26,14 27,16 27,18 C19,16 11,16 3,16Z`, vertical `FF4B4D`@0, `D9203D`@.58, `990D2B`@1; fold `M32,20 C30,17 29,13 27,11 C24,8 21,9 19,10 C23,10 25,12 25,16 L27,18 C27,15 26,13 27,11 C30,12 30,18 32,20Z`, `85A20D30`; sheen `M7,12 C12,6 19,2.7 25,2.8 C19,3.5 13,7 10,12Z`, `55FF9794`; brim `M3.4,13.6 C10,12.3 21,12.6 26.7,14.1 C28.8,14.7 29.7,16.1 29.4,18.2 C29.1,20.1 28,21 26,21 C20,20.7 10,20.5 3,21 C0.7,21 0.1,19.6 0.6,17.5 C0.9,15.7 1.7,14.2 3.4,13.6Z` and the ball, an ellipse around (34.2, 21) with radii 3.8 and 3.25, both vertical `FFFEF8`@0, `F7F0EB`@.55, `D7CAD0`@1. On the 30 px logo: 38x25, mirrored, 8 px to the left of and 15 px above it. On Verity: 102 % of the ball's width, 44 % of its height, 43 % of the hat above the ball.

**DSN-031 Prints and snowball.** Print: a pad 1.6x1.2 and three toes .6x.7 (radii), ice, starting at 65 % opacity. Snowball: radius 3.1, ice, in an arc 17 px high that ends 12 px lower than it began.

**DSN-035 Switch.** Instrument: outline corners 2, the knob moves 14 px. Frutiger Aero: rim 1 px `B02B5E7B`; knob radius 9.5, vertical `FFFFFF`@0, `E5FAFF`@.55, `A8DBF0`@1; sheen on the pill `9EFFFFFF` to `36FFFFFF`.

**DSN-036 Bolt.** `M12.6,1.6 L8.4,6.6 L11,6.6 L9.6,10.4 L13.8,5.4 L11.2,5.4 Z`, white, black outline 0.9 px.

**DSN-038 Drawn symbols.** Weather, 16x16, line 1.3, round ends:

| Kind | Outline |
|---|---|
| Cloud | `M4.5,12.5 H11.8 A2.7,2.7 0 0 0 12,7.1 A4,4 0 0 0 4.6,7.8 A2.35,2.35 0 0 0 4.5,12.5 Z` |
| Clear, day | circle of radius 3 around (8, 8), eight rays from 5 to 6.6 |
| Clear, night | `M10,2.6 A5.6,5.6 0 1 0 13.4,11.2 A4.6,4.6 0 0 1 10,2.6 Z` |
| Partly cloudy | the cloud at 85 %, moved by (1.6, 1.8); day: circle of radius 2 around (5.6, 5.4), rays from 3.4 to 4.5; night: `M5.6,1.8 A3.6,3.6 0 1 0 8.6,6.6 A2.8,2.8 0 0 1 5.6,1.8 Z` |
| Fog | `M2.5,5.5 H13.5 M4,8.5 H12 M2.5,11.5 H13.5` |
| Drizzle, rain, snow, thunder | the cloud 2.2 higher, and: `M6,12.2 L5.5,13.6 M10,12.2 L9.5,13.6`; `M5,12 L4,14.6 M8,12 L7,14.6 M11,12 L10,14.6`; three circles of 1.1 px at (5, 13), (8, 14.4), (11, 13); `M8.6,11 L7,13.2 H9 L7.6,15.4` |

- Media, filled, scaled to the size of use: play `M3,1 L16,9 L3,17 Z`; pause `M3,1 L7,1 L7,17 L3,17 Z M11,1 L15,1 L15,17 L11,17 Z`; next `M1,2 L9,9 L1,16 Z M9,2 L17,9 L9,16 Z`; previous is its mirror image.
- Update badge, 20 px: a disc `0A84FF` of radius 10 with a white arrow (1.5 px). While loading the disc has radius 7.4 and a ring of radius 9, 1.8 px, runs around it: `00FF88` on `49494D`.

**DSN-041 Holm window.** Button corners 7 (made smaller as in DSN-005); second button: card colour with a border ink `24`. Text field: ink `1F`, border ink `24`, corners 8 (made smaller likewise), padding 10,7, text 13 px, hint in the faint colour. Rank pill: 10 px bold, padding 6,1, corners 8 (instrument 2), 6 px after the name. Initials semibold. A question lies in a card with a 1 px border and a shadow (4 px down, blur 24, `73000000`); the window behind it is blurred by 5 and darkened with `64000000`.

## Cross-area behaviour
- The notch takes fill, edge and corners from the design; its shape and motion: OVL-002, OVL-017.
- Restart for design, accent and language, one banner for all: OVL-043.
- *Animations* off stops cover fades, sky fades, Verity's motion, equaliser and winter motion: OVL-019.
- Drawing stops when nothing moves; Verity and snow only redraw while they are seen: OVL-030.
- Jelly changes the shared motion of the notch and the window: OVL-020, HUB-012. The word is *typed* on the General page; there is no search for it.
- The Design and Winter pages sit in the Holm window: HUB-021, HUB-014. Switches there wait for *Apply* (HUB-006); a design tile and the accent do not.
- The cover's colours and the equaliser: MED-006, MED-007, MED-008. Three built-in designs have the wash, 22 do not.
- Imported designs are kept in the data folder and never deleted: SET-026. Whether Holm asks before the same name replaces a design is decided here (DSN-007).
- `ShowVerity`, `VerityInClosedNotch`, `SkyColors` and the old `InstrumentLook` travel with the account; `Design`, `AccentColor`, `Jelly`, `VerityFedAt` and all winter settings do not: SET-018, ACC-012.
- Weather decides sky and amount of snow: TLB-001. Its icons: TLB-002; they are drawn in ink, not in one colour per kind.
- The large clock's colour "Theme" is the design's ink, "Auto" the cover's colour, else the sky's: TLA-011.
- Verity's achievement: HUB-024. Verity and music or volume: MED-027.
- A message silenced by quiet hours or mute also leaves Verity calm: NTF-010, NTF-011.
- Usage ring and tool marks: AI-011, AI-016.
- Candle on timers and Focumon, ribbon on Beam transfers: TLA-005, TLB-023, BEA-013.
- The default colour of a face and its initials are the friends area's rule (a new group's colour is also sent to its members); this area only draws the face: FRD-016.
- The picture test covers winter, Verity and the designs: OVL-046.

## Owner decisions
| ID | Question | Options | Planner's default |
|---|---|---|---|
| DSN-001 | Four designs describe things that are not there (Retro 98: "3D edges and a blue title bar"; also Material, Mica, Dot Matrix). Change the words or the look? | (a) correct the descriptions; (b) draw what they promise | (a): no design changes its look unasked |
| DSN-002 | Must Holm restart to change design and accent? | (a) change at once, no restart; (b) restart with a button, as before | (b) for the first version, as described; (a) later if the new drawing code makes it easy |
| DSN-003 | Should the chosen design and accent travel to your other computers with the Holm account? | (a) no, each computer keeps its own; (b) yes, but an imported design exists only where it was imported | (a), and the old instrument switch no longer changes another computer |
| DSN-004 | Translate the names of the accent colours and give them to screen readers? | (a) yes; (b) leave them English | (a) |
| DSN-007 | Own designs: (1) Ask before a design with the same name is replaced? (2) Add a way to remove one? (3) Should designs based on Prism Glass, Aero and the like also get the artwork? (4) Refuse hard-to-read designs more strictly? | (1) ask / replace silently; (2) button / only by deleting the file; (3) yes / colours only; (4) stricter / as before | (1) ask; (2) no button for now; (3) colours only, or existing designs would change; (4) as before, or designs that work today would stop loading |
| DSN-008 | In designs without cover colours the volume slider was white (ink) until the first song had played, then in the accent colour. Use the accent from the start? | (a) yes; (b) as before | (a) |
| DSN-011 | Menus, tooltips and text fields in the notch are dark in every design, and the empty part of the AI usage ring is always dark grey. Should they follow the design? (Also decides AI-011.) | (a) yes, only warning and brand colours stay fixed; (b) leave them dark | (a) |
| DSN-014 | In Dot Matrix a title with an accented letter (Ü, É) loses its dots, so German and French pages look mixed. | (a) leave it; (b) draw dots for accented letters too | (a) |
| DSN-024 | "Sky colours" does nothing in 22 of the 25 designs. | (a) show the switch disabled and say why; (b) give every design a sky; (c) leave it silent | (a) |
| DSN-025 | The winter switches do nothing from January to November. | (a) show the page all year and say "in December"; (b) show the page only in December; (c) leave it | (a) |
| DSN-032 | Keep the hidden joke "jelly"? It adds special cases to all motion code. (Also decides OVL-020 and HUB-012.) | (a) keep it, as an extra built last, and show its switch while it is on; (b) drop it | Decided by the planner: (a). It exists in 2.10.1 and nothing is dropped |
| DSN-033 | Give every button in the notch a name for screen readers? | (a) yes; (b) no, as before | (a) |
| DSN-034 | Should sliders tell screen readers their name and value? | (a) yes; (b) no, as before | (a) |
| DSN-035 | Should switches tell screen readers on or off, and keep the knob visible on light colours? | (a) yes; (b) no, as before | (a) |
| DSN-040 | Five symbols in the icon font are never shown (link, a second speaker, open lock, sync, usage). | (a) leave them out; (b) keep them | (a) |

## Not carried over
- Typing Verity's name on the General page to find her (2.1.0): replaced by an ordinary switch in 2.3.0.
- The settings member `Verity`: ignored on purpose, because old files have it switched on for everybody.
- The "Instrument look" switch on the General page (1.12.11): replaced by the Design page in 1.14.0; its saved value is still read once (DSN-003).
- The black instrument look as the only look (1.12.9, 1.12.10): withdrawn in 1.12.11, now the design Instrument.
- The winter palette of an early test build (value 16 in `WinterFeatures`, `WinterMode`): never released; the value stays reserved and is ignored.
- An unused hook that should run when the hidden jelly switch appears: nothing was ever attached to it.
- A finer system timer on Windows during jelly motion: a means of the old drawing code, not a behaviour.
- The note in the old icon-font readme that Windows uses the system's own symbol font: not true, both use Holm's font.
