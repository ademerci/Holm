//! Steps D.1 to D.7 and the state table *Share view* of `transfer.md` (BEA-002, BEA-003): chips, hint line, the
//! "same" rule that keeps the highlight, and the events of the open view. Timers are `notch-cards.md`'s; here they
//! arrive as events.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Friend {
    pub key: String,
    pub name: String,
    pub colour: String,
    pub picture: String,
    pub online: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub address: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chip {
    Friend(String),
    OwnComputer(String),
    Lan(String),
    Phone,
    Shelf,
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Drag,
    Click,
}

/// What may open a view (D.1).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    pub from_holm: bool,
    pub slot_taken: bool,
    pub calls_busy: bool,
    pub phone_link: bool,
}

fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The people shown: friends, own computers, the LAN peers that are kept (D.2).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct People {
    pub friends: Vec<Friend>,
    pub own: Vec<Own>,
    pub peers: Vec<Peer>,
}

impl People {
    /// D.2: own computers by name (case ignored) then id; peers named like an own computer (blanks and case
    /// ignored) left out, then the first 6 by name.
    pub fn sorted(mut self) -> People {
        self.own
            .sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
        let own: Vec<String> = self.own.iter().map(|o| fold(&o.name)).collect();
        self.peers.retain(|p| !own.contains(&fold(&p.name)));
        self.peers.sort_by_key(|p| p.name.to_lowercase());
        self.peers.truncate(6);
        self
    }

    /// BEA-002 "same": friends by key, name, colour and picture; own by id and name; peers by id, name, address.
    pub fn same(&self, o: &People) -> bool {
        let f = |v: &[Friend]| -> Vec<(String, String, String, String)> {
            v.iter()
                .map(|f| {
                    (
                        f.key.clone(),
                        f.name.clone(),
                        f.colour.clone(),
                        f.picture.clone(),
                    )
                })
                .collect()
        };
        f(&self.friends) == f(&o.friends) && self.own == o.own && self.peers == o.peers
    }
}

pub fn chips(p: &People, beam_on: bool) -> Vec<Chip> {
    if !beam_on {
        return vec![Chip::Shelf];
    }
    let mut c: Vec<Chip> = p
        .friends
        .iter()
        .map(|f| Chip::Friend(f.key.clone()))
        .collect();
    c.extend(p.own.iter().map(|o| Chip::OwnComputer(o.id.clone())));
    c.extend(p.peers.iter().map(|x| Chip::Lan(x.id.clone())));
    c.extend([Chip::Phone, Chip::Shelf, Chip::Code]);
    c
}

/// D.4: the first of BEA-002's five lines that matches.
pub fn hint(p: &People, mode: Mode, beam_on: bool) -> String {
    if mode == Mode::Click {
        return if beam_on {
            "Click where it should go."
        } else {
            "Click Shelf to keep it here."
        }
        .into();
    }
    if !beam_on {
        return "Drop it on Shelf to keep it here and drag it out later.".into();
    }
    if !p.friends.is_empty() {
        let base = "Drop it on a friend, on someone nearby, or on Code.";
        return match p.friends.iter().filter(|f| f.online).count() {
            0 => base.into(),
            1 => format!("{base} One friend is online."),
            n => format!("{base} {n} friends are online."),
        };
    }
    if p.peers.is_empty() {
        return "No one with Holm on this network – drop it on Code to send it anywhere.".into();
    }
    "Drop it on a person, or on Code to send it anywhere.".into()
}

/// D.1 title.
pub fn title(items: &[String], beam_on: bool) -> String {
    let name = if items.len() == 1 {
        let p = &items[0];
        format!("“{}”", p.rsplit(['/', '\\']).next().unwrap_or(p))
    } else {
        format!("{} files", items.len())
    };
    if beam_on {
        format!("Send {name}")
    } else {
        name
    }
}

/// Columns of the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewEvent {
    Enter {
        items: Vec<String>,
        mode: Mode,
        gate: Gate,
    },
    Over(Chip),
    DropOn(Chip),
    DropBeside,
    PointerLeft,
    NoSign,
    Ended,
    People(People),
    BeamOff,
    QuestionTakesSlot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ViewOut {
    /// `Nearby(Query)` and `ShareViewOpened` (D.3).
    Opened,
    /// P.1 to this chip with these items (Shelf: `ShelfAdd`).
    Send(Chip, Vec<String>),
    Say(String),
    /// `notch-cards.md` arms its close timer, in ms.
    ArmClose(u32),
    /// `TargetPicking(None)` for a closed click-mode view.
    PickingEnded,
    Closed,
}

#[derive(Clone, Debug)]
pub struct ShareView {
    pub items: Vec<String>,
    pub mode: Mode,
    pub people: People,
    pub chips: Vec<Chip>,
    pub highlighted: Option<Chip>,
    pub beam_on: bool,
}

/// `None` is *Closed*.
pub fn on(
    view: &mut Option<ShareView>,
    people: &People,
    beam_on: bool,
    ev: ViewEvent,
) -> Vec<ViewOut> {
    let Some(v) = view else {
        let ViewEvent::Enter { items, mode, gate } = ev else {
            return vec![];
        };
        if gate.from_holm
            || gate.slot_taken
            || gate.calls_busy
            || gate.phone_link
            || items.is_empty()
        {
            return vec![];
        }
        let people = people.clone().sorted();
        *view = Some(ShareView {
            chips: chips(&people, beam_on),
            items,
            mode,
            people,
            highlighted: None,
            beam_on,
        });
        return vec![ViewOut::Opened];
    };
    let close = |view: &mut Option<ShareView>, mut out: Vec<ViewOut>| {
        if view.as_ref().is_some_and(|v| v.mode == Mode::Click) {
            out.push(ViewOut::PickingEnded);
        }
        *view = None;
        out.push(ViewOut::Closed);
        out
    };
    match ev {
        ViewEvent::Enter { items, .. } => {
            if !items.is_empty() {
                v.items = items;
            }
            vec![]
        }
        ViewEvent::Over(c) => {
            if v.chips.contains(&c) {
                v.highlighted = Some(c);
            }
            vec![]
        }
        ViewEvent::DropOn(c) => {
            if !v.chips.contains(&c) {
                return on(view, people, beam_on, ViewEvent::DropBeside);
            }
            let items = v.items.clone();
            close(view, vec![ViewOut::Send(c, items)])
        }
        ViewEvent::DropBeside => {
            if v.mode == Mode::Click {
                return vec![];
            }
            let t = if v.beam_on {
                "Drop it on a person or on “Code”"
            } else {
                "Drop it on “Shelf” to keep it here"
            };
            close(view, vec![ViewOut::Say(t.into())])
        }
        ViewEvent::PointerLeft => vec![ViewOut::ArmClose(if v.mode == Mode::Drag {
            250
        } else {
            900
        })],
        ViewEvent::NoSign | ViewEvent::Ended | ViewEvent::QuestionTakesSlot => close(view, vec![]),
        ViewEvent::People(p) => {
            let p = p.sorted();
            if !p.same(&v.people) {
                v.chips = chips(&p, v.beam_on);
                if v.highlighted.as_ref().is_some_and(|h| !v.chips.contains(h)) {
                    v.highlighted = None;
                }
            }
            v.people = p;
            vec![]
        }
        ViewEvent::BeamOff => {
            v.beam_on = false;
            v.chips = vec![Chip::Shelf];
            if v.highlighted != Some(Chip::Shelf) {
                v.highlighted = None;
            }
            vec![]
        }
    }
}
