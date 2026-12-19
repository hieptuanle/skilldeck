//! Native GPUI desktop app for skilldeck, designed with Google Stitch (Precision Dark).
//!
//! Primary navigation lives in a fixed 220px left sidebar:
//!   WORKSPACE: Overview (sync topology & concepts), Skills (inventory matrix + inspector)
//!   SETTINGS:  Configuration (guided skills.toml editor), Raw skills.toml

mod config_view;
mod overview_view;
mod skills_view;
mod theme;

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    App, Application, Bounds, ClickEvent, Context, FocusHandle, FontWeight, KeyBinding,
    KeyDownEvent, Menu, MenuItem, SharedString, Window, WindowBounds, WindowOptions, actions, div,
    prelude::*, px, size,
};

use skilldeck_core::manifest::{HostConfig, Manifest};
use skilldeck_core::paths;
use skilldeck_core::remote;
use skilldeck_core::scanner::{self, HostSnapshot, SkillRecord, SourceKind};
use skilldeck_core::sync::{self, SyncOptions};

use config_view::{AddExternalForm, AddRepoForm, FormField};
use theme::{Palette, alpha};

actions!(skilldeck, [Quit, Refresh, CloseOverlay, FocusSearch]);

const POLL: Duration = Duration::from_secs(45);
const SIDEBAR_W: f32 = 224.0;

#[cfg(target_os = "linux")]
fn check_vulkan() -> anyhow::Result<()> {
    if std::env::var_os("VK_ICD_FILENAMES").is_some()
        || std::env::var_os("VK_DRIVER_FILES").is_some()
    {
        return Ok(());
    }
    let mut dirs: Vec<PathBuf> = ["/usr/share", "/usr/local/share", "/etc"]
        .iter()
        .map(PathBuf::from)
        .collect();
    if let Some(x) = std::env::var_os("XDG_DATA_DIRS") {
        dirs.extend(std::env::split_paths(&x));
    }
    dirs.push(paths::home_dir().join(".local/share"));
    let found = dirs.iter().any(|d| {
        std::fs::read_dir(d.join("vulkan/icd.d"))
            .map(|mut it| it.any(|e| e.is_ok()))
            .unwrap_or(false)
    });
    if found {
        Ok(())
    } else {
        anyhow::bail!(
            "no Vulkan driver found (no vulkan/icd.d/*.json); GUI needs Vulkan on Linux. CLI works without it."
        )
    }
}

#[derive(Debug, Default, Clone)]
pub struct LaunchOptions {
    /// Initial screen: overview | skills | skills-machines | config | config-machines | config-repo | config-external | config-agents | raw
    pub page: Option<String>,
    /// Optional skill name to pre-select in the Skill Inspector
    pub select: Option<String>,
}

pub fn run(repo_dir: PathBuf, opts: LaunchOptions) -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    check_vulkan()?;

    Application::new().run(move |cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.bind_keys([
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("ctrl-q", Quit, None),
            KeyBinding::new("cmd-r", Refresh, None),
            KeyBinding::new("ctrl-r", Refresh, None),
            KeyBinding::new("f5", Refresh, None),
            KeyBinding::new("escape", CloseOverlay, None),
            KeyBinding::new("cmd-f", FocusSearch, None),
            KeyBinding::new("ctrl-f", FocusSearch, None),
        ]);
        cx.set_menus(vec![Menu {
            name: "skilldeck".into(),
            items: vec![
                MenuItem::action("Refresh", Refresh),
                MenuItem::separator(),
                MenuItem::action("Quit skilldeck", Quit),
            ],
        }]);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(1320.0), px(820.0)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("skilldeck".into()),
                    ..Default::default()
                }),
                app_id: Some("skilldeck".into()),
                window_min_size: Some(size(px(860.0), px(540.0))),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("skilldeck");
                let view = cx.new(|cx| SkilldeckView::new(repo_dir, opts, window, cx));
                let focus = view.read(cx).root_focus.clone();
                window.focus(&focus);
                view
            },
        );
        if let Err(e) = opened {
            eprintln!("skilldeck: could not open window: {e:#}");
            cx.quit();
        }
        cx.activate(true);
    });
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NavPage {
    Overview,
    Skills,
    Configuration,
    RawToml,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SkillsPivot {
    ByAgent,
    ByMachine,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfigSection {
    Machines,
    RepoSkills,
    ExternalPacks,
    AgentPaths,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SourceFilter {
    All,
    InRepo,
    RepoManifest,
    External,
    LinkedRepo,
    Local,
}

impl SourceFilter {
    pub(crate) fn label(self) -> &'static str {
        match self {
            SourceFilter::All => "All",
            SourceFilter::InRepo => "In-Repo",
            SourceFilter::RepoManifest => "Repo-Linked",
            SourceFilter::External => "External",
            SourceFilter::LinkedRepo => "Linked",
            SourceFilter::Local => "Local",
        }
    }

    pub(crate) fn matches(self, kind: &SourceKind) -> bool {
        match self {
            SourceFilter::All => true,
            SourceFilter::InRepo => *kind == SourceKind::InRepo,
            SourceFilter::RepoManifest => *kind == SourceKind::RepoManifest,
            SourceFilter::External => *kind == SourceKind::External,
            SourceFilter::LinkedRepo => *kind == SourceKind::LinkedRepo,
            SourceFilter::Local => *kind == SourceKind::Local,
        }
    }
}

pub(crate) struct PeerState {
    pub(crate) name: String,
    pub(crate) _cfg: HostConfig,
    pub(crate) result: Result<HostSnapshot, String>,
}

struct Gathered {
    manifest: Manifest,
    manifest_raw: Option<String>,
    local: HostSnapshot,
    peers: Vec<PeerState>,
}

fn gather_local_only(repo_dir: &PathBuf) -> Result<(Manifest, Option<String>, HostSnapshot), String> {
    let manifest = Manifest::load(repo_dir).map_err(|e| format!("{e:#}"))?;
    let raw = std::fs::read_to_string(repo_dir.join("skills.toml")).ok();
    let local = scanner::scan_local(&manifest, repo_dir, None);
    Ok((manifest, raw, local))
}

fn gather_all(repo_dir: &PathBuf) -> Result<Gathered, String> {
    let manifest = Manifest::load(repo_dir).map_err(|e| format!("{e:#}"))?;
    let manifest_raw = std::fs::read_to_string(repo_dir.join("skills.toml")).ok();
    let (self_host, _) = manifest.detect_host(None);
    let peers_cfg = manifest.peer_hosts(&self_host);

    let (local, peers_res) = std::thread::scope(|s| {
        let p = s.spawn(|| remote::fetch_all_peers(&peers_cfg));
        let l = scanner::scan_local(&manifest, repo_dir, None);
        (l, p.join().unwrap_or_default())
    });

    let peers = peers_res
        .into_iter()
        .map(|(name, cfg, r)| PeerState {
            name,
            _cfg: cfg,
            result: r.map_err(|e| format!("{e:#}")),
        })
        .collect();

    Ok(Gathered {
        manifest,
        manifest_raw,
        local,
        peers,
    })
}

pub struct SkilldeckView {
    pub(crate) repo_dir: PathBuf,
    pub(crate) manifest: Option<Manifest>,
    pub(crate) manifest_raw: Option<String>,
    pub(crate) local: Option<HostSnapshot>,
    pub(crate) peers: Vec<PeerState>,
    error: Option<String>,
    refreshing: bool,
    pub(crate) syncing: bool,
    pub(crate) flash: Option<(bool, String)>,
    pub(crate) nav_page: NavPage,
    pub(crate) skills_pivot: SkillsPivot,
    pub(crate) config_section: ConfigSection,
    pub(crate) source_filter: SourceFilter,
    pub(crate) issues_only: bool,
    pub(crate) search: String,
    pub(crate) search_active: bool,
    pub(crate) selected_skill: Option<String>,
    pub(crate) config_focus_host: Option<String>,
    pub(crate) add_repo_form: Option<AddRepoForm>,
    pub(crate) add_ext_form: Option<AddExternalForm>,
    pub(crate) focused_field: Option<FormField>,
    pub(crate) confirm_delete: Option<String>,
    root_focus: FocusHandle,
    pub(crate) mono: SharedString,
}

impl SkilldeckView {
    fn new(
        repo_dir: PathBuf,
        opts: LaunchOptions,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (nav_page, skills_pivot, config_section) = match opts.page.as_deref() {
            Some("skills") | Some("skills-agent") => {
                (NavPage::Skills, SkillsPivot::ByAgent, ConfigSection::Machines)
            }
            Some("skills-machines") | Some("machines") => {
                (NavPage::Skills, SkillsPivot::ByMachine, ConfigSection::Machines)
            }
            Some("config") | Some("config-machines") => {
                (NavPage::Configuration, SkillsPivot::ByAgent, ConfigSection::Machines)
            }
            Some("config-repo") => {
                (NavPage::Configuration, SkillsPivot::ByAgent, ConfigSection::RepoSkills)
            }
            Some("config-external") => (
                NavPage::Configuration,
                SkillsPivot::ByAgent,
                ConfigSection::ExternalPacks,
            ),
            Some("config-agents") => (
                NavPage::Configuration,
                SkillsPivot::ByAgent,
                ConfigSection::AgentPaths,
            ),
            Some("raw") | Some("toml") => {
                (NavPage::RawToml, SkillsPivot::ByAgent, ConfigSection::Machines)
            }
            _ => (NavPage::Overview, SkillsPivot::ByAgent, ConfigSection::Machines),
        };
        let fonts = cx.text_system().all_font_names();
        let mono = [
            "JetBrains Mono",
            "SF Mono",
            "Menlo",
            "DejaVu Sans Mono",
            "Liberation Mono",
        ]
        .into_iter()
        .find(|f| fonts.iter().any(|n| n == f))
        .unwrap_or("monospace");

        let initial_manifest = Manifest::load(&repo_dir).ok();
        let initial_raw = std::fs::read_to_string(repo_dir.join("skills.toml")).ok();
        let initial_local = initial_manifest
            .as_ref()
            .map(|m| scanner::scan_local(m, &repo_dir, None));

        cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |v, cx| v.refresh(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
        })
        .detach();

        Self {
            repo_dir,
            manifest: initial_manifest,
            manifest_raw: initial_raw,
            local: initial_local,
            peers: Vec::new(),
            error: None,
            refreshing: false,
            syncing: false,
            flash: None,
            nav_page,
            skills_pivot,
            config_section,
            source_filter: SourceFilter::All,
            issues_only: false,
            search: String::new(),
            search_active: false,
            selected_skill: opts.select,
            config_focus_host: None,
            add_repo_form: None,
            add_ext_form: None,
            focused_field: None,
            confirm_delete: None,
            root_focus: cx.focus_handle(),
            mono: SharedString::from(mono),
        }
    }

    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        cx.notify();

        let repo_dir = self.repo_dir.clone();
        let fetch_peers = (self.nav_page == NavPage::Skills
            && self.skills_pivot == SkillsPivot::ByMachine)
            || self.peers.is_empty();

        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    if fetch_peers {
                        gather_all(&repo_dir)
                    } else {
                        gather_local_only(&repo_dir).map(|(manifest, manifest_raw, local)| Gathered {
                            manifest,
                            manifest_raw,
                            local,
                            peers: Vec::new(),
                        })
                    }
                })
                .await;

            let _ = this.update(cx, |v, cx| {
                v.refreshing = false;
                match res {
                    Ok(g) => {
                        v.error = None;
                        v.manifest = Some(g.manifest);
                        v.manifest_raw = g.manifest_raw;
                        v.local = Some(g.local);
                        if fetch_peers {
                            v.peers = g.peers;
                        }
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn trigger_sync(&mut self, pull: bool, cx: &mut Context<Self>) {
        if self.syncing {
            return;
        }
        self.syncing = true;
        self.flash = Some((
            true,
            if pull {
                "Pulling & syncing skills…".into()
            } else {
                "Applying manifest & syncing…".into()
            },
        ));
        cx.notify();

        let repo_dir = self.repo_dir.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    let opts = SyncOptions {
                        pull,
                        prune: true,
                        ..Default::default()
                    };
                    sync::run_sync(&repo_dir, &opts).map_err(|e| format!("{e:#}"))
                })
                .await;

            let _ = this.update(cx, |v, cx| {
                v.syncing = false;
                match res {
                    Ok(rep) => {
                        let msg = if rep.warnings.is_empty() {
                            format!(
                                "Synced {} ({} slots verified, {} changes)",
                                rep.host,
                                rep.linked_slots,
                                rep.actions.len()
                            )
                        } else {
                            format!(
                                "Synced {} with {} warning(s): {}",
                                rep.host,
                                rep.warnings.len(),
                                rep.warnings[0]
                            )
                        };
                        v.flash = Some((rep.warnings.is_empty(), msg));
                        v.refresh(cx);
                    }
                    Err(e) => {
                        v.flash = Some((false, format!("Sync failed: {e}")));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn filtered_skills<'a>(&self, snap: &'a HostSnapshot) -> Vec<&'a SkillRecord> {
        let q = self.search.trim().to_lowercase();
        snap.skills
            .iter()
            .filter(|s| self.source_filter.matches(&s.source))
            .filter(|s| !self.issues_only || s.has_issue())
            .filter(|s| {
                if q.is_empty() {
                    return true;
                }
                s.name.to_lowercase().contains(&q)
                    || s.description.to_lowercase().contains(&q)
                    || s.origin
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&q)
            })
            .collect()
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();

        if (ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control) && key == "v" {
            if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                let clean = clip.replace(['\r', '\n'], "");
                if self.nav_page == NavPage::Configuration {
                    if let Some(buf) = self.active_form_field_mut() {
                        buf.push_str(&clean);
                        cx.notify();
                    }
                } else if self.nav_page == NavPage::Skills {
                    self.search_active = true;
                    self.search.push_str(&clean);
                    cx.notify();
                }
            }
            return;
        }

        if ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control {
            return;
        }

        if self.nav_page == NavPage::Configuration && self.focused_field.is_some() {
            match key {
                "tab" => {
                    self.cycle_form_field();
                    cx.notify();
                }
                "enter" => self.submit_active_form(cx),
                "backspace" => {
                    if let Some(buf) = self.active_form_field_mut() {
                        buf.pop();
                        cx.notify();
                    }
                }
                _ => {
                    if let Some(ch) = &ev.keystroke.key_char {
                        if !ch.is_empty() && ch.chars().all(|c| !c.is_control()) {
                            if let Some(buf) = self.active_form_field_mut() {
                                buf.push_str(ch);
                                cx.notify();
                            }
                        }
                    }
                }
            }
            return;
        }

        if self.nav_page != NavPage::Skills {
            return;
        }

        if key == "backspace" {
            if !self.search.is_empty() {
                self.search.pop();
                cx.notify();
            }
            return;
        }
        if key == "/" && !self.search_active {
            self.search_active = true;
            cx.notify();
            return;
        }
        if let Some(ch) = &ev.keystroke.key_char {
            if self.search_active || (!ch.is_empty() && ch.chars().all(|c| !c.is_control())) {
                self.search_active = true;
                self.search.push_str(ch);
                cx.notify();
            }
        }
    }

    fn render_sidebar(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let repo_display = paths::contract_tilde(&self.repo_dir);
        let total = self.local.as_ref().map(|s| s.skills.len()).unwrap_or(0);
        let issues = self.local.as_ref().map(|s| s.issues.len()).unwrap_or(0);
        let host = self
            .local
            .as_ref()
            .map(|s| s.host.clone())
            .unwrap_or_else(|| "…".to_string());

        let nav_item = |id: &'static str,
                        label: &'static str,
                        page: NavPage,
                        active: bool,
                        cx: &mut Context<Self>| {
            div()
                .id(id)
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(if active {
                    alpha(p.accent, 0.16)
                } else {
                    alpha(p.sidebar, 0.0)
                })
                .hover(|s| {
                    s.bg(if active {
                        alpha(p.accent, 0.2)
                    } else {
                        p.surface_hover
                    })
                })
                .flex()
                .items_center()
                .justify_between()
                .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                    v.nav_page = page;
                    v.confirm_delete = None;
                    cx.notify();
                }))
                .child(
                    div()
                        .text_size(px(13.0))
                        .font_weight(if active {
                            FontWeight::MEDIUM
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if active { p.accent } else { p.text })
                        .child(label),
                )
        };

        div()
            .w(px(SIDEBAR_W))
            .flex_shrink_0()
            .h_full()
            .bg(p.sidebar)
            .border_r_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .justify_between()
            // Top: Brand + Navigation sections
            .child(
                div()
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(20.0))
                    // App identity
                    .child(
                        div()
                            .px(px(6.0))
                            .pt(px(2.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .w(px(22.0))
                                            .h(px(22.0))
                                            .rounded(px(6.0))
                                            .bg(alpha(p.accent, 0.2))
                                            .border_1()
                                            .border_color(alpha(p.accent, 0.45))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(11.0))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(p.accent)
                                            .child("S"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(14.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child("skilldeck"),
                                    ),
                            )
                            .child(
                                div()
                                    .px(px(6.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .bg(p.canvas)
                                    .border_1()
                                    .border_color(p.border)
                                    .font_family(self.mono.clone())
                                    .text_size(px(10.0))
                                    .text_color(p.muted)
                                    .child(host),
                            ),
                    )
                    // WORKSPACE section
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .px(px(10.0))
                                    .pb(px(4.0))
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.subtle)
                                    .child("WORKSPACE"),
                            )
                            .child(nav_item(
                                "nav-overview",
                                "Overview",
                                NavPage::Overview,
                                self.nav_page == NavPage::Overview,
                                cx,
                            ))
                            .child(nav_item(
                                "nav-skills",
                                "Skills",
                                NavPage::Skills,
                                self.nav_page == NavPage::Skills,
                                cx,
                            )),
                    )
                    // SETTINGS section (clearly distinct from Workspace!)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(3.0))
                            .child(
                                div()
                                    .px(px(10.0))
                                    .pb(px(4.0))
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.subtle)
                                    .child("SETTINGS"),
                            )
                            .child(nav_item(
                                "nav-config",
                                "Configuration",
                                NavPage::Configuration,
                                self.nav_page == NavPage::Configuration,
                                cx,
                            ))
                            .child(nav_item(
                                "nav-raw",
                                "Raw skills.toml",
                                NavPage::RawToml,
                                self.nav_page == NavPage::RawToml,
                                cx,
                            )),
                    ),
            )
            // Bottom footer: repo status + primary Sync Now button
            .child(
                div()
                    .p(px(14.0))
                    .border_t_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        div()
                            .font_family(self.mono.clone())
                            .text_size(px(11.0))
                            .text_color(p.muted)
                            .child(repo_display),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(
                                        if issues == 0 { p.good } else { p.warn },
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .text_color(p.muted)
                                            .child(format!("{total} skills · {issues} issues")),
                                    ),
                            )
                            .child(
                                div()
                                    .id("sb-refresh")
                                    .cursor_pointer()
                                    .text_size(px(11.0))
                                    .text_color(p.subtle)
                                    .hover(|s| s.text_color(p.text))
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                        v.refresh(cx);
                                    }))
                                    .child(if self.refreshing { "…" } else { "↻" }),
                            ),
                    )
                    .child(
                        div()
                            .id("sb-sync-now")
                            .w_full()
                            .py(px(7.0))
                            .rounded(px(6.0))
                            .bg(p.accent_solid)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.accent_text)
                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                v.trigger_sync(true, cx);
                            }))
                            .child(if self.syncing {
                                "Syncing…"
                            } else {
                                "Sync Now"
                            }),
                    ),
            )
    }
}

impl Render for SkilldeckView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_appearance(window.appearance());

        div()
            .id("skilldeck-root")
            .track_focus(&self.root_focus)
            .on_action(cx.listener(|v, _: &Refresh, _, cx| v.refresh(cx)))
            .on_action(cx.listener(|v, _: &CloseOverlay, _, cx| {
                if v.add_repo_form.is_some() || v.add_ext_form.is_some() {
                    v.add_repo_form = None;
                    v.add_ext_form = None;
                    v.focused_field = None;
                } else if v.confirm_delete.is_some() {
                    v.confirm_delete = None;
                } else if !v.search.is_empty() {
                    v.search.clear();
                    v.search_active = false;
                } else {
                    v.selected_skill = None;
                }
                cx.notify();
            }))
            .on_action(cx.listener(|v, _: &FocusSearch, _, cx| {
                v.nav_page = NavPage::Skills;
                v.search_active = true;
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_row()
            .bg(p.canvas)
            .text_color(p.text)
            // Fixed Left Navigation Sidebar
            .child(self.render_sidebar(p, cx))
            // Main Workspace Column
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    // Optional Flash Banner
                    .when_some(self.flash.clone(), |el, (ok, msg)| {
                        let col = if ok { p.good } else { p.bad };
                        el.child(
                            div()
                                .px(px(24.0))
                                .py(px(8.0))
                                .bg(alpha(col, 0.12))
                                .border_b_1()
                                .border_color(alpha(col, 0.3))
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().text_size(px(12.0)).text_color(col).child(msg))
                                .child(
                                    div()
                                        .id("dismiss-flash")
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(p.muted)
                                        .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                            v.flash = None;
                                            cx.notify();
                                        }))
                                        .child("Dismiss"),
                                ),
                        )
                    })
                    // Optional Error Banner
                    .when_some(self.error.clone(), |el, err| {
                        el.child(
                            div()
                                .px(px(24.0))
                                .py(px(8.0))
                                .bg(alpha(p.bad, 0.12))
                                .border_b_1()
                                .border_color(alpha(p.bad, 0.35))
                                .text_size(px(12.0))
                                .text_color(p.bad)
                                .child(format!("Error loading skills.toml: {err}")),
                        )
                    })
                    // Active Page
                    .child(match self.nav_page {
                        NavPage::Overview => self.render_overview_page(p, cx).into_any_element(),
                        NavPage::Skills => self.render_skills_page(p, cx).into_any_element(),
                        NavPage::Configuration => self.render_config_page(p, cx).into_any_element(),
                        NavPage::RawToml => self.render_raw_toml_page(p, cx).into_any_element(),
                    }),
            )
    }
}
