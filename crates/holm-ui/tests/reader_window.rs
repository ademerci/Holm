//! Real system: a hidden window gets its reader adapter before it is shown (6.1), and a reader's connect and
//! action events travel through the event loop proxy into `Bridge`. Linux CI runs it under Xvfb.

use accesskit::{Action, ActionRequest, NodeId, TreeId};
use accesskit_winit::{Event, WindowEvent};
use holm_ui::a11y::{Control, Kind, ReaderIntent, tree};
use holm_ui::reader::{Bridge, Reply};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent as WinitWindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::window::{Window, WindowId};

struct App {
    proxy: EventLoopProxy<Event>,
    bridge: Bridge,
    window: Option<Window>,
    controls: Vec<Control>,
    replies: Vec<Reply>,
}

impl ApplicationHandler<Event> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let w = el
            .create_window(Window::default_attributes().with_visible(false))
            .expect("window");
        self.bridge.add_window(el, &w, self.proxy.clone());
        assert!(self.bridge.has_window(w.id()));
        // What the adapter sends when a reader connects, then a click by the reader.
        let id = w.id();
        self.proxy
            .send_event(Event {
                window_id: id,
                window_event: WindowEvent::InitialTreeRequested,
            })
            .unwrap();
        self.proxy
            .send_event(Event {
                window_id: id,
                window_event: WindowEvent::ActionRequested(ActionRequest {
                    action: Action::Click,
                    target_tree: TreeId::ROOT,
                    target_node: NodeId(2),
                    data: None,
                }),
            })
            .unwrap();
        self.window = Some(w);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, ev: Event) {
        let reply = self.bridge.handle(&ev, &self.controls);
        if reply == Reply::SendTree {
            let controls = self.controls.clone();
            self.bridge.update(ev.window_id, move || {
                tree("Holm", &controls, None, &|s| s.to_string()).expect("named")
            });
        }
        self.replies.push(reply);
        if self.replies.len() == 2 {
            el.exit();
        }
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WinitWindowEvent) {
        if let Some(w) = &self.window {
            self.bridge.process_event(w, &event);
        }
    }
}

#[test]
fn hidden_window_gets_adapter_and_reader_events() {
    let mut b = EventLoop::<Event>::with_user_event();
    #[cfg(windows)]
    winit::platform::windows::EventLoopBuilderExtWindows::with_any_thread(&mut b, true);
    #[cfg(target_os = "linux")]
    winit::platform::x11::EventLoopBuilderExtX11::with_any_thread(&mut b, true);
    let el = b.build().expect("event loop");
    let mut app = App {
        proxy: el.create_proxy(),
        bridge: Bridge::default(),
        window: None,
        controls: vec![Control {
            id: 1,
            kind: Some(Kind::Button),
            fixed: Some("Notes".into()),
            ..Default::default()
        }],
        replies: vec![],
    };
    el.run_app(&mut app).expect("run");
    assert_eq!(
        app.replies,
        vec![Reply::SendTree, Reply::Act(ReaderIntent::Click(1))]
    );
    assert!(
        app.bridge
            .readers
            .is_active(app.window.as_ref().unwrap().id())
    );
}
