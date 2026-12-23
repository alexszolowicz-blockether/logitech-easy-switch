use std::time::Duration;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::group_box::{GroupBox, GroupBoxVariants as _};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::TabBar;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
    Render, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
    div, px,
};
use les::config::{self, Config, WHEEL_FORCE, WheelMode};
use les::mover::MouseSettings;
use les::net;
use les::status::{self, DeviceStatus, FetchError, Status};
use toml_edit::Value;

use crate::settings_file;

const REFRESH: Duration = Duration::from_secs(1);
const HERE: &str = if cfg!(target_os = "macos") {
    "this Mac"
} else {
    "this PC"
};
const WHEEL_MODES: [(WheelMode, &str, &str); 3] = [
    (
        WheelMode::Auto,
        "Automatic",
        "Clicks, and spins freely when you turn it fast.",
    ),
    (WheelMode::Ratchet, "Clicks", "Always clicks line by line."),
    (WheelMode::Free, "Free spin", "Always spins freely."),
];
const LOW_BATTERY: [(u8, &str); 4] = [(0, "Off"), (10, "10%"), (20, "20%"), (30, "30%")];

type StatusResult = Result<Status, FetchError>;

pub struct SettingsWindow {
    config: Result<Config, String>,
    here: Option<StatusResult>,
    peer: Option<StatusResult>,
    /// Why the last change was not saved or not applied.
    problem: Option<String>,
    dpi: Entity<SliderState>,
    force: Entity<SliderState>,
    _refresh: Task<()>,
    _sliders: [Subscription; 2],
}

impl SettingsWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dpi = cx.new(|_| SliderState::new().min(200.).max(8000.).step(50.));
        let force = cx.new(|_| {
            SliderState::new()
                .min(f32::from(*WHEEL_FORCE.start()))
                .max(f32::from(*WHEEL_FORCE.end()))
                .step(1.)
        });
        let sliders = [
            cx.subscribe(&dpi, |this, _, event, cx| match event {
                SliderEvent::Change(_) => cx.notify(),
                SliderEvent::Release(value) => this.change("dpi", value.start() as i64, cx),
            }),
            cx.subscribe(&force, |this, _, event, cx| match event {
                SliderEvent::Change(_) => cx.notify(),
                SliderEvent::Release(value) => this.change("wheel_force", value.start() as i64, cx),
            }),
        ];
        let refresh = cx.spawn_in(window, async move |this, cx| {
            loop {
                let status = cx
                    .background_spawn(async {
                        let config = config::load().ok()?;
                        Some((status::fetch(config.listen), status::fetch(config.peer)))
                    })
                    .await;
                let shown = this.update_in(cx, |this, window, cx| {
                    let (here, peer) = status.unzip();
                    // Read only now: asking takes a while if a computer is
                    // off, and the user may have changed something since.
                    this.show(load_config(), here, peer, window, cx);
                });
                if shown.is_err() {
                    return;
                }
                cx.background_executor().timer(REFRESH).await;
            }
        });
        let mut this = Self {
            config: Err(String::new()),
            here: None,
            peer: None,
            problem: None,
            dpi,
            force,
            _refresh: refresh,
            _sliders: sliders,
        };
        this.show(load_config(), None, None, window, cx);
        this
    }

    fn show(
        &mut self,
        config: Result<Config, String>,
        here: Option<StatusResult>,
        peer: Option<StatusResult>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if config == self.config && here == self.here && peer == self.peer {
            return;
        }
        let before = (self.config.clone(), self.mouse());
        (self.config, self.here, self.peer) = (config, here, peer);
        // Only on news, or a slider would jump back while it is being dragged.
        if before != (self.config.clone(), self.mouse()) {
            self.move_sliders(window, cx);
        }
        cx.notify();
    }

    fn move_sliders(&self, window: &mut Window, cx: &mut Context<Self>) {
        let mouse = self.mouse();
        let config = self.config.as_ref().ok();
        if let Some(range) = mouse.and_then(|m| m.dpi) {
            let dpi = config.and_then(|c| c.dpi).unwrap_or(range.current);
            self.dpi.update(cx, |slider, cx| {
                slider.set_min(range.min.into(), window, cx);
                slider.set_max(range.max.into(), window, cx);
                slider.set_step(range.step.into(), window, cx);
                slider.set_value(f32::from(dpi), window, cx);
            });
        }
        if let Some(config) = config {
            self.force.update(cx, |slider, cx| {
                slider.set_value(f32::from(config.wheel_force), window, cx)
            });
        }
    }

    /// The mouse's own settings, once the daemon here has seen it.
    fn mouse(&self) -> Option<MouseSettings> {
        self.here.as_ref()?.as_ref().ok()?.mouse_settings
    }

    fn wheel_mode(&self) -> Option<WheelMode> {
        let config = self.config.as_ref().ok()?;
        config.wheel.or(Some(self.mouse()?.wheel?.mode))
    }

    /// Saves one setting and has the daemon apply it.
    fn change(&mut self, key: &'static str, value: impl Into<Value>, cx: &mut Context<Self>) {
        let value = value.into();
        let result = settings_file::set(key, value).and_then(|()| Ok(config::load()?));
        match result {
            Ok(config) => {
                self.config = Ok(config);
                self.problem = None;
                cx.spawn(async move |this, cx| {
                    let reply = cx
                        .background_spawn(async move { net::request(config.listen, "reload") })
                        .await;
                    let problem = match reply {
                        Ok(reply) if reply == "ok" => None,
                        Ok(reply) => Some(reply),
                        Err(_) => Some("Saved, but lesd is not running to apply it.".into()),
                    };
                    let _ = this.update(cx, |this, cx| {
                        this.problem = problem;
                        cx.notify();
                    });
                })
                .detach();
            }
            Err(error) => self.problem = Some(format!("{error:#}")),
        }
        cx.notify();
    }

    fn devices(&self, cx: &Context<Self>) -> impl IntoElement {
        let here = self.here.as_ref().and_then(|s| s.as_ref().ok()).copied();
        let peer = self.peer.as_ref().and_then(|s| s.as_ref().ok()).copied();
        let row = |name: &'static str, pick: fn(&Status) -> DeviceStatus| {
            let here = here.as_ref().map(pick).filter(|d| d.connected);
            let peer = peer.as_ref().map(pick).filter(|d| d.connected);
            let place: SharedString = match (&here, &peer) {
                (Some(_), _) => format!("On {HERE}").into(),
                (None, Some(_)) => "On the other computer".into(),
                (None, None) => "Not connected".into(),
            };
            let battery = here.or(peer).and_then(|d| d.battery).map(|b| {
                let charging = if b.charging { ", charging" } else { "" };
                SharedString::from(format!("{}%{charging}", b.percent))
            });
            div()
                .h_flex()
                .justify_between()
                .child(div().v_flex().child(name).child(note(place, cx)))
                .children(battery)
        };
        let other = match (&self.here, &self.peer) {
            (Some(Err(error)), _) => Some(format!("lesd on {HERE} {error}.")),
            (_, Some(Err(error))) => Some(format!("lesd on the other computer {error}.")),
            _ => None,
        };
        GroupBox::new()
            .outline()
            .child(row("Keyboard", |s| s.keyboard))
            .child(row("Mouse", |s| s.mouse))
            .children(other.map(|text| problem(text, cx)))
    }

    fn switching(&self, config: &Config, cx: &mut Context<Self>) -> impl IntoElement {
        GroupBox::new()
            .outline()
            .title("Switching")
            .child(self.switch(
                "follow",
                "Mouse follows the keyboard",
                "When Easy-Switch moves the keyboard.",
                config.follow,
                cx,
            ))
    }

    fn icon(&self, config: &Config, cx: &mut Context<Self>) -> impl IntoElement {
        let label = if cfg!(target_os = "macos") {
            "Show in the menu bar"
        } else {
            "Show next to the clock"
        };
        GroupBox::new().outline().title("Icon").child(self.switch(
            "tray",
            label,
            "Battery levels and a way to this window.",
            config.tray,
            cx,
        ))
    }

    /// A row that turns the setting `key` on and off.
    fn switch(
        &self,
        key: &'static str,
        label: &'static str,
        text: &'static str,
        on: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .h_flex()
            .justify_between()
            .child(div().v_flex().child(label).child(note(text, cx)))
            .child(
                Switch::new(key)
                    .accessibility_label(label)
                    .checked(on)
                    .on_change(
                        cx.listener(move |this, on: &bool, _, cx| this.change(key, *on, cx)),
                    ),
            )
    }

    fn pointer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let range = self.mouse().and_then(|m| m.dpi);
        let dpi = self.dpi.read(cx).value().start() as u16;
        GroupBox::new()
            .outline()
            .title("Pointer")
            .map(|group| match range {
                None => group.child(note(self.no_mouse(), cx)),
                Some(range) => group
                    .child(
                        div()
                            .h_flex()
                            .justify_between()
                            .child("Sensitivity")
                            .child(format!("{dpi} DPI")),
                    )
                    .child(Slider::new(&self.dpi).accessibility_label("Sensitivity"))
                    .child(
                        div()
                            .h_flex()
                            .justify_between()
                            .child(note("Higher moves the pointer further.", cx))
                            .child(
                                Button::new("default-dpi")
                                    .ghost()
                                    .xsmall()
                                    .label(format!("Use default ({})", range.default))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.change("dpi", i64::from(range.default), cx);
                                        this.move_sliders(window, cx);
                                    })),
                            ),
                    ),
            })
    }

    fn wheel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let group = GroupBox::new().outline().title("Scroll wheel");
        let Some(mode) = self.wheel_mode() else {
            return group.child(note(self.no_mouse(), cx));
        };
        let selected = WHEEL_MODES.iter().position(|m| m.0 == mode).unwrap_or(0);
        group
            .child(
                TabBar::new("wheel")
                    .segmented()
                    .w_full()
                    .children(WHEEL_MODES.map(|(_, name, _)| name))
                    .selected_index(selected)
                    .on_click(cx.listener(|this, index: &usize, _, cx| {
                        let mode = match WHEEL_MODES[*index].0 {
                            WheelMode::Auto => "auto",
                            WheelMode::Ratchet => "ratchet",
                            WheelMode::Free => "free",
                        };
                        this.change("wheel", mode, cx)
                    })),
            )
            .child(note(WHEEL_MODES[selected].2, cx))
            .when(mode == WheelMode::Auto, |group| {
                group
                    .child(
                        Slider::new(&self.force).accessibility_label("Speed that frees the wheel"),
                    )
                    .child(
                        div()
                            .h_flex()
                            .justify_between()
                            .child(note("Lets go easily", cx))
                            .child(note("Needs a hard spin", cx)),
                    )
            })
    }

    fn battery(&self, config: &Config, cx: &mut Context<Self>) -> impl IntoElement {
        // A percentage from the file that is not one of ours selects nothing.
        let selected = LOW_BATTERY
            .iter()
            .position(|(percent, _)| *percent == config.low_battery)
            .unwrap_or(LOW_BATTERY.len());
        GroupBox::new()
            .outline()
            .title("Low battery warning")
            .child(
                TabBar::new("battery")
                    .segmented()
                    .w_full()
                    .children(LOW_BATTERY.map(|(_, name)| name))
                    .selected_index(selected)
                    .on_click(cx.listener(|this, index: &usize, _, cx| {
                        this.change("low_battery", i64::from(LOW_BATTERY[*index].0), cx)
                    })),
            )
    }

    fn no_mouse(&self) -> &'static str {
        match self.here {
            Some(Ok(_)) => "Connect the mouse to this computer once to change this.",
            _ => "Waiting for lesd.",
        }
    }
}

impl Render for SettingsWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = div()
            .id("settings")
            .v_flex()
            .size_full()
            .overflow_y_scroll()
            .gap_3()
            .p_4()
            .text_sm()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground);
        let config = match &self.config {
            Ok(config) => *config,
            Err(error) => return content.child(problem(error.clone(), cx)),
        };
        content
            .child(self.devices(cx))
            .child(self.switching(&config, cx))
            .child(self.pointer(cx))
            .child(self.wheel(cx))
            .child(self.battery(&config, cx))
            .child(self.icon(&config, cx))
            .children(self.problem.clone().map(|text| problem(text, cx)))
            .child(
                div()
                    .h_flex()
                    .justify_between()
                    .child(note(format!("Saved on {HERE} only."), cx))
                    .child(
                        Button::new("open-config")
                            .ghost()
                            .xsmall()
                            .label("Show config file")
                            .on_click(|_, _, cx| cx.reveal_path(&config::path())),
                    ),
            )
    }
}

/// With the error as text, so that two results can be compared.
fn load_config() -> Result<Config, String> {
    config::load().map_err(|error| error.to_string())
}

fn note(text: impl Into<SharedString>, cx: &Context<SettingsWindow>) -> impl IntoElement {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn problem(text: String, cx: &Context<SettingsWindow>) -> impl IntoElement {
    div()
        .w_full()
        .text_xs()
        .text_color(cx.theme().danger)
        .child(text)
        .pt(px(2.))
}
