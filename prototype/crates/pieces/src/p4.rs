//! P4 of prototype.md part A: a 980 x 740 window (Classic) with one text field named `Test`, edited with
//! parley's `PlainEditor`. The run drives the field through the same handlers that real keys and the
//! system input method use (winit `Ime` events), checks the pass lines a runner can see, and ends;
//! `--pose hold` keeps the window open afterwards for the hand checks (Japanese input, Narrator, Orca).
use super::*;
use parley::{BoundingBox, PlainEditor, StyleProperty};
use winit::event::{Ime, Modifiers};

/// One sample per language for the word movement and selection checks (made-up text).
const SAMPLES: [(&str, &str); 3] = [
    ("German", "Grüße aus Zürich, schöne Äpfel"),
    ("Japanese", "日本語の入力をテストします"),
    ("Arabic", "مرحبا بالعالم العربي"),
];
/// The field's box in logical px, and the text's inset in it.
const FIELD: (f32, f32, f32, f32) = (20.0, 60.0, 940.0, 120.0);
const PAD: f32 = 12.0;
const SIZE: f32 = 18.0;

#[derive(Clone, Debug)]
pub(crate) enum Step {
    /// Word movement and selection over one sample, then the field is emptied.
    Words(usize),
    Ime(Ime),
    /// Checks the composed text sits at the cursor and the candidate box got `ime_cursor_area`.
    CheckCompose(&'static str),
    Final,
}

fn script() -> Vec<Step> {
    let pre = |t: &str| Step::Ime(Ime::Preedit(t.into(), Some((t.len(), t.len()))));
    vec![
        Step::Words(0),
        Step::Words(1),
        Step::Words(2),
        Step::Ime(Ime::Enabled),
        Step::Ime(Ime::Commit("Grüße, ".into())),
        pre("にほんご"),
        Step::CheckCompose("にほんご"),
        pre("日本語"),
        Step::CheckCompose("日本語"),
        Step::Ime(Ime::Preedit(String::new(), None)),
        Step::Ime(Ime::Commit("日本語".into())),
        Step::Ime(Ime::Commit(", مرحبا بالعالم".into())),
        Step::Final,
    ]
}

#[derive(Default)]
pub(crate) struct P4 {
    pub hold: bool,
    pub(crate) win: Option<Win>,
    pub(crate) ed: Option<PlainEditor<()>>,
    pub(crate) a11y: Option<accesskit_winit::Adapter>,
    pub(crate) value: std::sync::Arc<std::sync::Mutex<String>>,
    pub(crate) mods: Modifiers,
    /// The last candidate box sent to the system, device px in the window.
    pub(crate) ime_area: Option<(f64, f64, f64, f64)>,
    pub(crate) steps: Vec<Step>,
    pub(crate) step: usize,
    pub(crate) next: Option<Instant>,
}

fn tree(value: &str) -> accesskit::TreeUpdate {
    use accesskit::{Node, NodeId, Role, Tree, TreeUpdate};
    let mut win = Node::new(Role::Window);
    win.set_label("Holm prototype P4");
    win.set_children(vec![NodeId(1)]);
    let mut field = Node::new(Role::TextInput);
    field.set_label("Test");
    field.set_value(value);
    field.set_children(vec![NodeId(2)]);
    // The text itself as one run: AT-SPI's Text interface (Orca) needs it, UI Automation reads the value.
    let mut run = Node::new(Role::TextRun);
    run.set_value(value);
    run.set_character_lengths(value.chars().map(|c| c.len_utf8() as u8).collect::<Vec<_>>());
    TreeUpdate { nodes: vec![(NodeId(0), win), (NodeId(1), field), (NodeId(2), run)], tree: Some(Tree::new(NodeId(0))), focus: NodeId(1) }
}

/// Gives the tree with the field's current value whenever a screen reader turns the adapter on.
struct Current(std::sync::Arc<std::sync::Mutex<String>>);
impl accesskit::ActivationHandler for Current {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        Some(tree(&self.0.lock().unwrap()))
    }
}

impl P4 {
    fn origin(c: &Ctx) -> (f64, f64) {
        ((FIELD.0 + PAD) as f64 * c.scale, (FIELD.1 + PAD) as f64 * c.scale)
    }

    /// After every change: picture, screen reader value, candidate box.
    fn changed(&mut self, c: &mut Ctx) {
        let s = c.scale as f32;
        let ed = self.ed.as_mut().unwrap();
        let l = ed.layout(&mut c.text.fcx, &mut c.text.lcx).clone();
        let (ox, oy) = Self::origin(c);
        let (w, h) = self.win.as_ref().unwrap().size;
        c.p.begin(w, h);
        c.p.fill_path(&rounded(0.0, 0.0, w as f32, h as f32, 0.0), &Brush::Solid(argb(paint::CLASSIC.fill)));
        let label = c.text.layout("Test", 13.0, 600.0, s, None);
        draw_text(&mut c.p, &label, FIELD.0 * s, (FIELD.1 - 24.0) * s, &Brush::Solid(argb(paint::CLASSIC.dim)));
        let (fx, fy, fw, fh) = FIELD;
        c.p.fill_path(&rounded(fx * s, fy * s, fw * s, fh * s, 10.0 * s), &Brush::Solid(argb(0x1FFFFFFF)));
        let r = |b: BoundingBox| rounded(ox as f32 + b.x0 as f32, oy as f32 + b.y0 as f32, (b.x1 - b.x0) as f32, (b.y1 - b.y0) as f32, 0.0);
        for (b, _) in ed.selection_geometry() {
            c.p.fill_path(&r(b), &Brush::Solid(argb(0x990A84FF)));
        }
        draw_text(&mut c.p, &l, ox as f32, oy as f32, &Brush::Solid(argb(0xFFFFFFFF)));
        if let Some(range) = ed.raw_compose().clone() {
            // The composed text is underlined, as the system input methods expect.
            let mut under = Vec::new();
            parley::Selection::new(ed_cursor(&l, range.start), ed_cursor(&l, range.end)).geometry_with(&l, |b, _| under.push(b));
            for b in under {
                c.p.fill_path(&rounded(ox as f32 + b.x0 as f32, oy as f32 + b.y1 as f32 - s, (b.x1 - b.x0) as f32, s, 0.0), &Brush::Solid(argb(0xFFFFFFFF)));
            }
        }
        if let Some(b) = ed.cursor_geometry(1.5 * s) {
            c.p.fill_path(&r(b), &Brush::Solid(argb(0xFFFFFFFF)));
        }
        let px = c.p.finish().to_vec();
        let win = self.win.as_mut().unwrap();
        win.show(&px);
        let value = ed.raw_text().to_string();
        *self.value.lock().unwrap() = value.clone();
        if let Some(a) = self.a11y.as_mut() {
            a.update_if_active(|| tree(&value));
        }
        let b = ed.ime_cursor_area();
        let area = (ox + b.x0, oy + b.y0, b.x1 - b.x0, b.y1 - b.y0);
        win.w.set_ime_cursor_area(PhysicalPosition::new(area.0, area.1), PhysicalSize::new(area.2, area.3));
        self.ime_area = Some(area);
    }

    /// The input method's events, from the system or from the script.
    fn ime(&mut self, c: &mut Ctx, e: &Ime) {
        let mut d = self.ed.as_mut().unwrap().driver(&mut c.text.fcx, &mut c.text.lcx);
        match e {
            Ime::Preedit(t, cur) if !t.is_empty() => d.set_compose(t, *cur),
            Ime::Preedit(..) => d.clear_compose(),
            Ime::Commit(t) => d.insert_or_replace_selection(t),
            Ime::Enabled | Ime::Disabled => {}
        }
        self.changed(c);
    }

    /// Keys: text, arrows (Ctrl: by word, Shift: select), Home/End, Backspace/Delete, Ctrl+A.
    fn key(&mut self, c: &mut Ctx, k: &Key, text: Option<&str>) {
        let (ctrl, shift) = (self.mods.state().control_key(), self.mods.state().shift_key());
        let mut d = self.ed.as_mut().unwrap().driver(&mut c.text.fcx, &mut c.text.lcx);
        if d.editor.is_composing() {
            return; // the input method owns the keys while composing
        }
        match k {
            Key::Named(NamedKey::ArrowLeft) => match (ctrl, shift) {
                (true, true) => d.select_word_left(),
                (true, false) => d.move_word_left(),
                (false, true) => d.select_left(),
                _ => d.move_left(),
            },
            Key::Named(NamedKey::ArrowRight) => match (ctrl, shift) {
                (true, true) => d.select_word_right(),
                (true, false) => d.move_word_right(),
                (false, true) => d.select_right(),
                _ => d.move_right(),
            },
            Key::Named(NamedKey::Home) if shift => d.select_to_line_start(),
            Key::Named(NamedKey::Home) => d.move_to_line_start(),
            Key::Named(NamedKey::End) if shift => d.select_to_line_end(),
            Key::Named(NamedKey::End) => d.move_to_line_end(),
            Key::Named(NamedKey::Backspace) if ctrl => d.backdelete_word(),
            Key::Named(NamedKey::Backspace) => d.backdelete(),
            Key::Named(NamedKey::Delete) if ctrl => d.delete_word(),
            Key::Named(NamedKey::Delete) => d.delete(),
            Key::Character(ch) if ctrl && ch.as_str() == "a" => d.select_all(),
            _ => match text.filter(|t| !ctrl && !t.chars().any(char::is_control)) {
                Some(t) => d.insert_or_replace_selection(t),
                None => return,
            },
        }
        self.changed(c);
    }

    /// Word movement and selection over one sample, through the same calls as Ctrl+arrows and Ctrl+A.
    fn words(&mut self, c: &mut Ctx, i: usize) {
        let (lang, text) = SAMPLES[i];
        let mut d = self.ed.as_mut().unwrap().driver(&mut c.text.fcx, &mut c.text.lcx);
        d.editor.set_text(text);
        d.move_to_text_start();
        // Forward is right for left-to-right text, left for right-to-left text (word movement is visual).
        let rtl = d.layout().is_rtl();
        let mut stops = vec![0];
        let mut words = Vec::new();
        for _ in 0..40 {
            let from = d.editor.raw_selection().focus().index();
            if rtl { d.select_word_left() } else { d.select_word_right() }
            let to = d.editor.raw_selection().focus().index();
            words.push(text.get(from.min(to)..from.max(to)).unwrap_or("?").trim().to_string());
            d.collapse_selection();
            if to <= from {
                break;
            }
            stops.push(to);
        }
        words.retain(|w| !w.is_empty());
        let end = *stops.last().unwrap() == text.len();
        let bounds = stops.iter().all(|&b| text.is_char_boundary(b));
        d.select_all();
        let all = d.editor.selected_text() == Some(text);
        d.move_to_text_end();
        if rtl { d.select_word_right() } else { d.select_word_left() }
        let last = d.editor.selected_text().map(str::to_string).unwrap_or_default();
        self.changed(c);
        c.check(end && bounds && all && !last.is_empty() && words.len() > 1, format!(
            "{lang}: {} text, word stops {stops:?} reach the end: {end}, words {words:?}, Shift+Ctrl back from the end selects {last:?}, Ctrl+A selects all: {all}",
            if rtl { "right-to-left" } else { "left-to-right" }
        ));
        let mut d = self.ed.as_mut().unwrap().driver(&mut c.text.fcx, &mut c.text.lcx);
        d.editor.set_text("");
        d.move_to_text_end();
    }

    fn check_compose(&mut self, c: &mut Ctx, want: &str) {
        let ed = self.ed.as_ref().unwrap();
        let range = ed.raw_compose().clone().unwrap_or_default();
        let shown = ed.raw_text().get(range.clone()) == Some(want);
        // The caret (the input method put it at the end of the composed text) sits right after it.
        let at_cursor = ed.raw_selection().focus().index() == range.end && range.start > 0;
        let b = ed.ime_cursor_area();
        let (ox, oy) = Self::origin(c);
        let want_area = (ox + b.x0, oy + b.y0, b.x1 - b.x0, b.y1 - b.y0);
        let sent = self.ime_area == Some(want_area) && want_area.2 > 0.0 && want_area.3 > 0.0;
        c.check(shown && at_cursor && sent, format!(
            "composing {want:?}: shown in bytes {range:?} of {:?}, at the cursor: {at_cursor}; candidate box at ime_cursor_area {:?}: {sent}",
            ed.raw_text(), self.ime_area.map(|a| (a.0.round(), a.1.round(), a.2.round(), a.3.round()))
        ));
    }

    fn finish(&mut self, c: &mut Ctx) {
        let ed = self.ed.as_mut().unwrap();
        let text = ed.raw_text().to_string();
        let l = ed.layout(&mut c.text.fcx, &mut c.text.lcx);
        // Every script has a font: no glyph 0 (the empty box) in the laid out field.
        let mut missing = 0;
        for line in l.lines() {
            for item in line.items() {
                if let parley::PositionedLayoutItem::GlyphRun(gr) = item {
                    missing += gr.positioned_glyphs().filter(|g| g.id == 0).count();
                }
            }
        }
        let want = "Grüße, 日本語, مرحبا بالعالم";
        c.check(text == want && missing == 0, format!("field value {text:?} (screen reader value), glyphs without a font: {missing}"));
    }
}

fn ed_cursor(l: &parley::Layout<()>, index: usize) -> parley::Cursor {
    parley::Cursor::from_byte_index(l, index, parley::Affinity::Downstream)
}

impl Piece for P4 {
    fn start(&mut self, c: &mut Ctx, el: &ActiveEventLoop) {
        let s = c.scale as f32;
        let mut ed = PlainEditor::new(SIZE);
        ed.set_scale(s);
        ed.set_width(Some((FIELD.2 - 2.0 * PAD) * s));
        ed.edit_styles().insert(StyleProperty::FontFamily("Inter, emoji".into()));
        self.ed = Some(ed);
        let win = Win::open(el, c, "Holm prototype P4", (VIEW.0 as f64, VIEW.1 as f64), (40.0, 40.0), false, false);
        self.a11y = Some(accesskit_winit::Adapter::with_direct_handlers(el, &win.w, Current(self.value.clone()), NoActions, NoActions));
        win.w.set_ime_allowed(true);
        let mut win = win;
        win.w.set_visible(true);
        // As P7: Windows refuses UpdateLayeredWindow on a window made layered while hidden.
        #[cfg(windows)]
        {
            win.pres = Win::presenter(&win.w);
        }
        self.win = Some(win);
        self.steps = script();
        self.changed(c);
    }
    fn tick(&mut self, c: &mut Ctx, _: &ActiveEventLoop, now: Instant) -> Option<Instant> {
        let next = *self.next.get_or_insert(now + 300 * MS);
        if now < next {
            return Some(next);
        }
        let Some(step) = self.steps.get(self.step).cloned() else {
            // Hand checks: stay open until the window is closed (then `event` empties `win`).
            return (self.hold && self.win.is_some()).then(|| now + Duration::from_secs(3600));
        };
        match step {
            Step::Words(i) => self.words(c, i),
            Step::Ime(e) => self.ime(c, &e),
            Step::CheckCompose(t) => self.check_compose(c, t),
            Step::Final => self.finish(c),
        }
        self.step += 1;
        self.next = Some(now + 100 * MS);
        self.next
    }
    fn event(&mut self, c: &mut Ctx, _: WindowId, e: &WindowEvent) {
        if let (Some(a), Some(w)) = (self.a11y.as_mut(), self.win.as_ref()) {
            a.process_event(&w.w, e);
        }
        if self.win.is_none() {
            return; // closed by hand
        }
        match e {
            WindowEvent::ModifiersChanged(m) => self.mods = *m,
            WindowEvent::Ime(i) => self.ime(c, i),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(c, &event.logical_key, event.text.as_deref())
            }
            WindowEvent::CloseRequested => {
                self.win = None;
                self.hold = false;
            }
            _ => {}
        }
    }
}
