//! Native GPUI visual matrix for skilldeck: skills x agents & hosts.

mod config_view;
mod theme;

use config_view::{AddExternalForm, AddRepoForm, FormField};

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use gpui::{
    App, Application, Bounds, ClickEvent, Context, FocusHandle, FontWeight, KeyBinding,
    KeyDownEvent, Menu, MenuItem, SharedString, Window, WindowBounds, WindowOptions, actions, div,
    prelude::*, px, size,
};

use skilldeck_core::manifest::{HostConfig, Manifest};
use skilldeck_core::paths;
use skilldeck_core::remote;
use skilldeck_core::scanner::{self, CellStatus, HostSnapshot, SkillRecord, SourceKind};
use skilldeck_core::sync::{self, SyncOptions};

use theme::{Palette, alpha};

actions!(skilldeck, [Quit, Refresh, CloseInspector, FocusSearch]);

const POLL: Duration = Duration::from_secs(45);
const SKILL_COL_W: f32 = 280.0;
const AGENT_COL_W: f32 = 104.0;
const HOST_COL_W: f32 = 148.0;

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

pub fn run(repo_dir: PathBuf) -> anyhow::Result<()> {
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
            KeyBinding::new("escape", CloseInspector, None),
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

        let bounds = Bounds::centered(None, size(px(1240.0), px(780.0)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("skilldeck".into()),
                    ..Default::default()
                }),
                app_id: Some("skilldeck".into()),
                window_min_size: Some(size(px(760.0), px(480.0))),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("skilldeck");
                let view = cx.new(|cx| SkilldeckView::new(repo_dir, window, cx));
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
enum ViewMode {
    ByAgent,
    ByHost,
    Config,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SourceFilter {
    All,
    InRepo,
    RepoManifest,
    External,
    LinkedRepo,
    Local,
}

impl SourceFilter {
    fn label(self) -> &'static str {
        match self {
            SourceFilter::All => "All",
            SourceFilter::InRepo => "in-repo",
            SourceFilter::RepoManifest => "repo-skill",
            SourceFilter::External => "external",
            SourceFilter::LinkedRepo => "linked-repo",
            SourceFilter::Local => "local",
        }
    }

    fn matches(self, kind: &SourceKind) -> bool {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum TierFilter {
    All,
    Common,
    Personal,
    LocalOnly,
    IssuesOnly,
}

impl TierFilter {
    fn label(self) -> &'static str {
        match self {
            TierFilter::All => "All tiers",
            TierFilter::Common => "common",
            TierFilter::Personal => "personal",
            TierFilter::LocalOnly => "local-only",
            TierFilter::IssuesOnly => "Issues only",
        }
    }
}

struct PeerState {
    name: String,
    _cfg: HostConfig,
    result: Result<HostSnapshot, String>,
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
    pub repo_dir: PathBuf,
    pub manifest: Option<Manifest>,
    pub manifest_raw: Option<String>,
    pub local: Option<HostSnapshot>,
    peers: Vec<PeerState>,
    error: Option<String>,
    refreshing: bool,
    syncing: bool,
    pub flash: Option<(bool, String)>,
    view_mode: ViewMode,
    source_filter: SourceFilter,
    tier_filter: TierFilter,
    search: String,
    search_active: bool,
    selected_skill: Option<String>,
    pub config_focus_host: Option<String>,
    pub show_raw_toml: bool,
    pub add_repo_form: Option<AddRepoForm>,
    pub add_ext_form: Option<AddExternalForm>,
    pub focused_field: Option<FormField>,
    pub confirm_delete: Option<String>,
    root_focus: FocusHandle,
    pub mono: SharedString,
}

impl SkilldeckView {
    fn new(repo_dir: PathBuf, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fonts = cx.text_system().all_font_names();
        let mono = [
            "Menlo",
            "SF Mono",
            "JetBrainsMono Nerd Font",
            "DejaVu Sans Mono",
            "Liberation Mono",
        ]
        .into_iter()
        .find(|f| fonts.iter().any(|n| n == f))
        .unwrap_or("monospace");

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
            manifest: None,
            manifest_raw: None,
            local: None,
            peers: Vec::new(),
            error: None,
            refreshing: false,
            syncing: false,
            flash: None,
            view_mode: ViewMode::ByAgent,
            source_filter: SourceFilter::All,
            tier_filter: TierFilter::All,
            search: String::new(),
            search_active: false,
            selected_skill: None,
            config_focus_host: None,
            show_raw_toml: true,
            add_repo_form: None,
            add_ext_form: None,
            focused_field: None,
            confirm_delete: None,
            root_focus: cx.focus_handle(),
            mono: SharedString::from(mono),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.refreshing {
            return;
        }
        self.refreshing = true;
        cx.notify();

        let repo_dir = self.repo_dir.clone();
        let fetch_peers = self.view_mode == ViewMode::ByHost || self.peers.is_empty();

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

    pub fn trigger_sync(&mut self, pull: bool, cx: &mut Context<Self>) {
        if self.syncing {
            return;
        }
        self.syncing = true;
        self.flash = Some((true, if pull { "Pulling & syncing…" } else { "Syncing…" }.into()));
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
                                "Synced {} ({} slots, {} changes)",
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

    fn filtered_skills<'a>(&self, snap: &'a HostSnapshot) -> Vec<&'a SkillRecord> {
        let q = self.search.trim().to_lowercase();
        snap.skills
            .iter()
            .filter(|s| self.source_filter.matches(&s.source))
            .filter(|s| match self.tier_filter {
                TierFilter::All => true,
                TierFilter::Common => s.tier.as_deref() == Some("common"),
                TierFilter::Personal => s.tier.as_deref() == Some("personal"),
                TierFilter::LocalOnly => s.tier.as_deref() == Some("local-only"),
                TierFilter::IssuesOnly => s.has_issue(),
            })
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

        // Support Cmd+V / Ctrl+V paste into active form fields
        if (ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control) && key == "v" {
            if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                let clean = clip.replace(['\r', '\n'], "");
                if self.view_mode == ViewMode::Config {
                    if let Some(buf) = self.active_form_field_mut() {
                        buf.push_str(&clean);
                        cx.notify();
                    }
                } else {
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

        // Route typing to Config inline forms when open
        if self.view_mode == ViewMode::Config && self.focused_field.is_some() {
            match key {
                "tab" => {
                    self.cycle_form_field();
                    cx.notify();
                }
                "enter" => {
                    self.submit_active_form(cx);
                }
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

        if self.view_mode == ViewMode::Config {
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

    pub(crate) fn render_badge(
        &self,
        label: impl Into<SharedString>,
        color: HslaColor,
        p: Palette,
    ) -> gpui::Div {
        div()
            .px(px(6.0))
            .py(px(1.5))
            .rounded(px(4.0))
            .bg(alpha(color.0, 0.16))
            .border_1()
            .border_color(alpha(color.0, 0.35))
            .text_size(px(11.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(if color.0 == p.muted { p.muted } else { color.0 })
            .child(label.into())
    }

    fn render_status_pill(&self, status: &CellStatus, text_override: Option<String>, p: Palette) -> impl IntoElement + use<> {
        let tone_col = p.tone(status.tone());
        let label = text_override.unwrap_or_else(|| status.label().to_string());
        if matches!(status, CellStatus::Absent | CellStatus::NotInTier) {
            return div()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(12.0))
                .text_color(alpha(p.muted, 0.55))
                .child(label);
        }
        div()
            .flex()
            .items_center()
            .gap(px(5.0))
            .px(px(7.0))
            .py(px(2.5))
            .rounded(px(5.0))
            .bg(alpha(tone_col, 0.14))
            .border_1()
            .border_color(alpha(tone_col, 0.32))
            .child(div().w(px(6.0)).h(px(6.0)).rounded_full().bg(tone_col))
            .child(
                div()
                    .text_size(px(11.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tone_col)
                    .child(label),
            )
    }

    fn render_inspector(&self, skill: &SkillRecord, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let source_col = p.source_color(&skill.source);
        let canon = skill.canonical_path.clone();
        let skill_md_path = canon.as_deref().map(|c| {
            let expanded = paths::expand_tilde(c);
            expanded.join("SKILL.md")
        });

        div()
            .w(px(380.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(p.surface)
            .border_l_1()
            .border_color(p.border)
            .child(
                // Inspector header
                div()
                    .px(px(14.0))
                    .py(px(12.0))
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(skill.name.clone()),
                            )
                            .child(
                                div()
                                    .id("close-inspector")
                                    .px(px(7.0))
                                    .py(px(2.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.surface2))
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                        v.selected_skill = None;
                                        cx.notify();
                                    }))
                                    .child("✕"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(self.render_badge(skill.source.label(), HslaColor(source_col), p))
                            .when_some(skill.tier.clone(), |el, t| {
                                el.child(self.render_badge(t, HslaColor(p.muted), p))
                            })
                            .when_some(skill.resolved_via.clone(), |el, via| {
                                el.child(self.render_badge(via, HslaColor(p.teal), p))
                            }),
                    ),
            )
            .child(
                // Scrollable body
                div()
                    .id("inspector-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    // Description
                    .when(!skill.description.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.text)
                                .child(skill.description.clone()),
                        )
                    })
                    // Origin & path
                    .child(
                        div()
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(p.surface2)
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .when_some(skill.origin.clone(), |el, o| {
                                el.child(
                                    div()
                                        .text_size(px(11.0))
                                        .text_color(p.muted)
                                        .child(format!("Origin: {o}")),
                                )
                            })
                            .when_some(skill.canonical_path.clone(), |el, cp| {
                                el.child(
                                    div()
                                        .font_family(self.mono.clone())
                                        .text_size(px(11.0))
                                        .text_color(p.text)
                                        .child(cp),
                                )
                            }),
                    )
                    // Quick action buttons
                    .when_some(skill_md_path, |el, md_p| {
                        let reveal_p = md_p.clone();
                        el.child(
                            div()
                                .flex()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .id("open-skill-md")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(5.0))
                                        .bg(alpha(p.accent, 0.16))
                                        .border_1()
                                        .border_color(alpha(p.accent, 0.35))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(alpha(p.accent, 0.25)))
                                        .text_size(px(12.0))
                                        .text_color(p.accent)
                                        .on_click(move |_: &ClickEvent, _, _| {
                                            #[cfg(target_os = "macos")]
                                            let _ = Command::new("open").arg(&md_p).spawn();
                                            #[cfg(not(target_os = "macos"))]
                                            let _ = Command::new("xdg-open").arg(&md_p).spawn();
                                        })
                                        .child("Open SKILL.md"),
                                )
                                .child(
                                    div()
                                        .id("reveal-skill-dir")
                                        .px(px(10.0))
                                        .py(px(5.0))
                                        .rounded(px(5.0))
                                        .bg(p.surface2)
                                        .border_1()
                                        .border_color(p.border)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(alpha(p.muted, 0.2)))
                                        .text_size(px(12.0))
                                        .text_color(p.text)
                                        .on_click(move |_: &ClickEvent, _, _| {
                                            if let Some(dir) = reveal_p.parent() {
                                                #[cfg(target_os = "macos")]
                                                let _ = Command::new("open").arg(dir).spawn();
                                                #[cfg(not(target_os = "macos"))]
                                                let _ = Command::new("xdg-open").arg(dir).spawn();
                                            }
                                        })
                                        .child("Open Folder"),
                                ),
                        )
                    })
                    // Agent status list
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.muted)
                                    .child("AGENTS ON THIS HOST"),
                            )
                            .children(skill.cells.iter().map(|(agent, cell)| {
                                div()
                                    .p(px(8.0))
                                    .rounded(px(5.0))
                                    .bg(p.surface2)
                                    .flex()
                                    .flex_col()
                                    .gap(px(3.0))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(p.text)
                                                    .child(agent.clone()),
                                            )
                                            .child(self.render_status_pill(&cell.status, None, p)),
                                    )
                                    .when_some(cell.target.clone(), |el, tgt| {
                                        el.child(
                                            div()
                                                .font_family(self.mono.clone())
                                                .text_size(px(10.5))
                                                .text_color(p.muted)
                                                .child(format!("→ {tgt}")),
                                        )
                                    })
                                    .when_some(cell.detail.clone(), |el, det| {
                                        el.child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(p.tone(cell.status.tone()))
                                                .child(det),
                                        )
                                    })
                            })),
                    )
                    // SKILL.md preview
                    .when(!skill.preview.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(11.0))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.muted)
                                        .child("SKILL.MD PREVIEW"),
                                )
                                .child(
                                    div()
                                        .p(px(10.0))
                                        .rounded(px(6.0))
                                        .bg(p.bg)
                                        .border_1()
                                        .border_color(p.border)
                                        .font_family(self.mono.clone())
                                        .text_size(px(11.0))
                                        .text_color(p.text)
                                        .child(skill.preview.clone()),
                                ),
                        )
                    }),
            )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct HslaColor(pub(crate) gpui::Hsla);

impl Render for SkilldeckView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::for_appearance(window.appearance());

        let total_skills = self.local.as_ref().map(|s| s.skills.len()).unwrap_or(0);
        let issue_count = self.local.as_ref().map(|s| s.issues.len()).unwrap_or(0);
        let host_label = self
            .local
            .as_ref()
            .map(|s| s.host.clone())
            .unwrap_or_else(|| "loading…".to_string());

        // Count by source for filter chips
        let mut src_counts: BTreeMap<SourceKind, usize> = BTreeMap::new();
        if let Some(snap) = &self.local {
            for s in &snap.skills {
                *src_counts.entry(s.source.clone()).or_insert(0) += 1;
            }
        }

        let filtered_names: Vec<String> = self
            .local
            .as_ref()
            .map(|snap| {
                self.filtered_skills(snap)
                    .into_iter()
                    .map(|s| s.name.clone())
                    .collect()
            })
            .unwrap_or_default();

        let selected_record = self.selected_skill.as_deref().and_then(|name| {
            self.local
                .as_ref()
                .and_then(|s| s.skills.iter().find(|r| r.name == name))
                .cloned()
        });

        let view_mode = self.view_mode;

        div()
            .id("skilldeck-root")
            .track_focus(&self.root_focus)
            .on_action(cx.listener(|v, _: &Refresh, _, cx| v.refresh(cx)))
            .on_action(cx.listener(|v, _: &CloseInspector, _, cx| {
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
                v.search_active = true;
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .text_color(p.text)
            // Top bar
            .child(
                div()
                    .px(px(16.0))
                    .py(px(11.0))
                    .bg(p.surface)
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .child(
                                div()
                                    .text_size(px(15.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child("skilldeck"),
                            )
                            .child(self.render_badge(host_label, HslaColor(p.accent), p))
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .child(format!(
                                        "{} shown / {} total",
                                        filtered_names.len(),
                                        total_skills
                                    )),
                            )
                            .child(self.render_badge(
                                if issue_count == 0 {
                                    "0 issues".to_string()
                                } else {
                                    format!("{issue_count} issues")
                                },
                                HslaColor(if issue_count == 0 { p.good } else { p.warn }),
                                p,
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            // Mode switcher
                            .child(
                                div()
                                    .flex()
                                    .p(px(2.0))
                                    .rounded(px(6.0))
                                    .bg(p.surface2)
                                    .border_1()
                                    .border_color(p.border)
                                    .child(
                                        div()
                                            .id("mode-agent")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if view_mode == ViewMode::ByAgent {
                                                alpha(p.accent, 0.22)
                                            } else {
                                                alpha(p.bg, 0.0)
                                            })
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if view_mode == ViewMode::ByAgent {
                                                p.accent
                                            } else {
                                                p.muted
                                            })
                                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                v.view_mode = ViewMode::ByAgent;
                                                cx.notify();
                                            }))
                                            .child("By Agent"),
                                    )
                                    .child(
                                        div()
                                            .id("mode-host")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if view_mode == ViewMode::ByHost {
                                                alpha(p.accent, 0.22)
                                            } else {
                                                alpha(p.bg, 0.0)
                                            })
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if view_mode == ViewMode::ByHost {
                                                p.accent
                                            } else {
                                                p.muted
                                            })
                                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                v.view_mode = ViewMode::ByHost;
                                                v.refresh(cx);
                                            }))
                                            .child("By Host"),
                                    )
                                    .child(
                                        div()
                                            .id("mode-config")
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if view_mode == ViewMode::Config {
                                                alpha(p.accent, 0.22)
                                            } else {
                                                alpha(p.bg, 0.0)
                                            })
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if view_mode == ViewMode::Config {
                                                p.accent
                                            } else {
                                                p.muted
                                            })
                                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                v.view_mode = ViewMode::Config;
                                                v.selected_skill = None;
                                                cx.notify();
                                            }))
                                            .child("Config"),
                                    ),
                            )
                            // Sync button
                            .child(
                                div()
                                    .id("btn-sync")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(alpha(p.good, 0.16))
                                    .border_1()
                                    .border_color(alpha(p.good, 0.35))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(alpha(p.good, 0.26)))
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.good)
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                        v.trigger_sync(true, cx);
                                    }))
                                    .child(if self.syncing { "Syncing…" } else { "Pull & Sync" }),
                            )
                            // Refresh button
                            .child(
                                div()
                                    .id("btn-refresh")
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(p.surface2)
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(alpha(p.muted, 0.2)))
                                    .text_size(px(12.0))
                                    .text_color(p.text)
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                        v.refresh(cx);
                                    }))
                                    .child(if self.refreshing { "Refreshing…" } else { "Refresh" }),
                            ),
                    ),
            )
            // Filter bar (only in ByAgent / ByHost views)
            .when(view_mode != ViewMode::Config, |el| el.child(
                div()
                    .px(px(16.0))
                    .py(px(8.0))
                    .bg(p.surface)
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    // Search box
                    .child(
                        div()
                            .id("search-box")
                            .w(px(210.0))
                            .px(px(9.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(p.bg)
                            .border_1()
                            .border_color(if self.search_active { p.accent } else { p.border })
                            .cursor_text()
                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                v.search_active = true;
                                cx.notify();
                            }))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.0))
                                    .text_color(if self.search.is_empty() { p.muted } else { p.text })
                                    .child(if self.search.is_empty() {
                                        "Filter skills… (type)".to_string()
                                    } else {
                                        self.search.clone()
                                    }),
                            )
                            .when(!self.search.is_empty(), |el| {
                                el.child(
                                    div()
                                        .id("clear-search")
                                        .cursor_pointer()
                                        .text_size(px(11.0))
                                        .text_color(p.muted)
                                        .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                            v.search.clear();
                                            v.search_active = false;
                                            cx.notify();
                                        }))
                                        .child("✕"),
                                )
                            }),
                    )
                    // Source filter pills
                    .children(
                        [
                            (SourceFilter::All, total_skills),
                            (
                                SourceFilter::InRepo,
                                *src_counts.get(&SourceKind::InRepo).unwrap_or(&0),
                            ),
                            (
                                SourceFilter::RepoManifest,
                                *src_counts.get(&SourceKind::RepoManifest).unwrap_or(&0),
                            ),
                            (
                                SourceFilter::External,
                                *src_counts.get(&SourceKind::External).unwrap_or(&0),
                            ),
                            (
                                SourceFilter::LinkedRepo,
                                *src_counts.get(&SourceKind::LinkedRepo).unwrap_or(&0),
                            ),
                            (
                                SourceFilter::Local,
                                *src_counts.get(&SourceKind::Local).unwrap_or(&0),
                            ),
                        ]
                        .into_iter()
                        .map(|(sf, count)| {
                            let active = self.source_filter == sf;
                            div()
                                .id(SharedString::from(format!("sf-{}", sf.label())))
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .cursor_pointer()
                                .bg(if active { alpha(p.accent, 0.2) } else { p.surface2 })
                                .border_1()
                                .border_color(if active { alpha(p.accent, 0.45) } else { p.border })
                                .text_size(px(11.5))
                                .text_color(if active { p.accent } else { p.muted })
                                .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                    v.source_filter = sf;
                                    cx.notify();
                                }))
                                .child(format!("{} ({count})", sf.label()))
                        }),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).bg(p.border))
                    // Tier filter pills
                    .children(
                        [
                            TierFilter::All,
                            TierFilter::Common,
                            TierFilter::Personal,
                            TierFilter::LocalOnly,
                            TierFilter::IssuesOnly,
                        ]
                        .into_iter()
                        .map(|tf| {
                            let active = self.tier_filter == tf;
                            let col = if tf == TierFilter::IssuesOnly { p.warn } else { p.teal };
                            div()
                                .id(SharedString::from(format!("tf-{}", tf.label())))
                                .px(px(8.0))
                                .py(px(3.0))
                                .rounded(px(5.0))
                                .cursor_pointer()
                                .bg(if active { alpha(col, 0.2) } else { p.surface2 })
                                .border_1()
                                .border_color(if active { alpha(col, 0.45) } else { p.border })
                                .text_size(px(11.5))
                                .text_color(if active { col } else { p.muted })
                                .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                    v.tier_filter = tf;
                                    cx.notify();
                                }))
                                .child(tf.label())
                        }),
                    ),
            ))
            // Flash banner
            .when_some(self.flash.clone(), |el, (ok, msg)| {
                let col = if ok { p.good } else { p.bad };
                el.child(
                    div()
                        .px(px(16.0))
                        .py(px(6.0))
                        .bg(alpha(col, 0.14))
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
                                .child("dismiss"),
                        ),
                )
            })
            // Error banner
            .when_some(self.error.clone(), |el, err| {
                el.child(
                    div()
                        .px(px(16.0))
                        .py(px(8.0))
                        .bg(alpha(p.bad, 0.14))
                        .border_b_1()
                        .border_color(alpha(p.bad, 0.35))
                        .text_size(px(12.0))
                        .text_color(p.bad)
                        .child(format!("Error loading skills.toml: {err}")),
                )
            })
            // Main area: Config view OR Matrix + optional Inspector
            .child(if view_mode == ViewMode::Config {
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_col()
                    .child(self.render_config_view(p, cx))
                    .into_any_element()
            } else {
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .flex_row()
                    .child(self.render_matrix(p, cx))
                    .when_some(selected_record, |el, rec| {
                        el.child(self.render_inspector(&rec, p, cx))
                    })
                    .into_any_element()
            })
    }
}

impl SkilldeckView {
    fn render_matrix(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(snap) = &self.local else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .child("Scanning skills…")
                .into_any_element();
        };

        let skills = self.filtered_skills(snap);

        match self.view_mode {
            ViewMode::ByAgent => {
                let agent_cols = snap.agent_columns.clone();
                let consumer_cols = snap.consumer_columns.clone();

                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    // Sticky column header
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(8.0))
                            .bg(p.surface2)
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .w(px(SKILL_COL_W))
                                    .flex_shrink_0()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.muted)
                                    .child("SKILL / SOURCE / TIER"),
                            )
                            .children(agent_cols.iter().map(|col| {
                                div()
                                    .w(px(AGENT_COL_W))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(col.to_uppercase())
                            }))
                            .children(consumer_cols.iter().map(|col| {
                                div()
                                    .w(px(AGENT_COL_W))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_center()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.teal)
                                    .child(col.to_uppercase())
                            })),
                    )
                    // Rows
                    .child(
                        div()
                            .id("agent-matrix-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .children(skills.into_iter().map(|skill| {
                                let is_selected = self.selected_skill.as_deref() == Some(&skill.name);
                                let sname = skill.name.clone();
                                let src_col = p.source_color(&skill.source);
                                div()
                                    .id(SharedString::from(format!("row-{}", skill.name)))
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .border_b_1()
                                    .border_color(alpha(p.border, 0.55))
                                    .bg(if is_selected {
                                        alpha(p.selected, 0.14)
                                    } else {
                                        p.bg
                                    })
                                    .hover(|s| {
                                        s.bg(if is_selected {
                                            alpha(p.selected, 0.18)
                                        } else {
                                            p.surface
                                        })
                                    })
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                        v.selected_skill = Some(sname.clone());
                                        cx.notify();
                                    }))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(px(SKILL_COL_W))
                                            .flex_shrink_0()
                                            .pr(px(10.0))
                                            .flex()
                                            .flex_col()
                                            .gap(px(3.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(p.text)
                                                    .child(skill.name.clone()),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(5.0))
                                                    .child(self.render_badge(
                                                        skill.source.label(),
                                                        HslaColor(src_col),
                                                        p,
                                                    ))
                                                    .when_some(skill.tier.clone(), |el, t| {
                                                        el.child(self.render_badge(
                                                            t,
                                                            HslaColor(p.muted),
                                                            p,
                                                        ))
                                                    }),
                                            ),
                                    )
                                    .children(agent_cols.iter().map(|col| {
                                        let cell = skill.cells.get(col);
                                        div()
                                            .w(px(AGENT_COL_W))
                                            .flex_shrink_0()
                                            .flex()
                                            .justify_center()
                                            .child(match cell {
                                                Some(c) => self.render_status_pill(&c.status, None, p),
                                                None => self.render_status_pill(&CellStatus::Absent, None, p),
                                            })
                                    }))
                                    .children(consumer_cols.iter().map(|col| {
                                        let cell = skill.consumers.get(col);
                                        div()
                                            .w(px(AGENT_COL_W))
                                            .flex_shrink_0()
                                            .flex()
                                            .justify_center()
                                            .child(match cell {
                                                Some(c) => self.render_status_pill(&c.status, None, p),
                                                None => self.render_status_pill(&CellStatus::Absent, None, p),
                                            })
                                    }))
                            })),
                    )
                    .into_any_element()
            }
            ViewMode::Config => div().into_any_element(),
            ViewMode::ByHost => {
                // Build host columns: local + peers (plus each host's consumers)
                let mut host_names: Vec<(String, Option<&HostSnapshot>, Option<&str>)> =
                    vec![(snap.host.clone(), Some(snap), None)];
                for peer in &self.peers {
                    match &peer.result {
                        Ok(ps) => host_names.push((peer.name.clone(), Some(ps), None)),
                        Err(e) => host_names.push((peer.name.clone(), None, Some(e.as_str()))),
                    }
                }

                // Union of filtered skill names
                let mut all_rows: BTreeSet<String> = skills.iter().map(|s| s.name.clone()).collect();
                if self.source_filter == SourceFilter::All
                    && self.tier_filter == TierFilter::All
                    && self.search.trim().is_empty()
                {
                    for (_, hs, _) in &host_names {
                        if let Some(h) = hs {
                            for sk in &h.skills {
                                all_rows.insert(sk.name.clone());
                            }
                        }
                    }
                }

                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(14.0))
                            .py(px(8.0))
                            .bg(p.surface2)
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .w(px(SKILL_COL_W))
                                    .flex_shrink_0()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.muted)
                                    .child("SKILL"),
                            )
                            .children(host_names.iter().map(|(hname, hs, err)| {
                                div()
                                    .w(px(HOST_COL_W))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .child(
                                        div()
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if err.is_some() { p.warn } else { p.text })
                                            .child(hname.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(p.muted)
                                            .child(if let Some(h) = hs {
                                                format!("{} skills", h.skills.len())
                                            } else {
                                                "unreachable / no bin".to_string()
                                            }),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .id("host-matrix-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .children(all_rows.into_iter().map(|sname| {
                                let local_rec = snap.skills.iter().find(|r| r.name == sname);
                                let is_selected = self.selected_skill.as_deref() == Some(&sname);
                                let click_name = sname.clone();
                                div()
                                    .id(SharedString::from(format!("hrow-{sname}")))
                                    .px(px(14.0))
                                    .py(px(7.0))
                                    .border_b_1()
                                    .border_color(alpha(p.border, 0.55))
                                    .bg(if is_selected { alpha(p.selected, 0.14) } else { p.bg })
                                    .hover(|s| s.bg(p.surface))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                        v.selected_skill = Some(click_name.clone());
                                        cx.notify();
                                    }))
                                    .flex()
                                    .items_center()
                                    .child(
                                        div()
                                            .w(px(SKILL_COL_W))
                                            .flex_shrink_0()
                                            .pr(px(10.0))
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(p.text)
                                                    .child(sname.clone()),
                                            )
                                            .when_some(local_rec, |el, r| {
                                                let col = p.source_color(&r.source);
                                                el.child(self.render_badge(
                                                    r.source.label(),
                                                    HslaColor(col),
                                                    p,
                                                ))
                                            }),
                                    )
                                    .children(host_names.iter().map(|(_hname, hs, _err)| {
                                        div()
                                            .w(px(HOST_COL_W))
                                            .flex_shrink_0()
                                            .flex()
                                            .justify_center()
                                            .child(match hs {
                                                None => self.render_status_pill(
                                                    &CellStatus::NotInTier,
                                                    Some("offline".into()),
                                                    p,
                                                ),
                                                Some(h) => {
                                                    if let Some(rec) =
                                                        h.skills.iter().find(|r| r.name == sname)
                                                    {
                                                        let (st, lbl) = summarize_host_skill(rec);
                                                        self.render_status_pill(&st, Some(lbl), p)
                                                    } else {
                                                        self.render_status_pill(
                                                            &CellStatus::Absent,
                                                            None,
                                                            p,
                                                        )
                                                    }
                                                }
                                            })
                                    }))
                            })),
                    )
                    .into_any_element()
            }
        }
    }
}

fn summarize_host_skill(rec: &SkillRecord) -> (CellStatus, String) {
    let total_agents = rec.cells.len();
    let present_agents = rec.cells.values().filter(|c| c.status.is_present()).count();
    let any_broken = rec
        .cells
        .values()
        .chain(rec.consumers.values())
        .any(|c| c.status == CellStatus::Broken);
    let any_issue = rec.has_issue();

    if any_broken {
        return (CellStatus::Broken, "broken".to_string());
    }
    if any_issue {
        return (
            CellStatus::Missing,
            format!("{present_agents}/{total_agents} warn"),
        );
    }
    if total_agents > 0 && present_agents > 0 {
        let mut label = format!("{present_agents}/{total_agents}");
        let active_consumers: Vec<&str> = rec
            .consumers
            .iter()
            .filter(|(_, c)| c.status.is_present())
            .map(|(n, _)| n.as_str())
            .collect();
        if !active_consumers.is_empty() {
            label.push_str(&format!(" +{}", active_consumers.join(",")));
        }
        return (CellStatus::Linked, label);
    }
    let active_consumers: Vec<&str> = rec
        .consumers
        .iter()
        .filter(|(_, c)| c.status.is_present())
        .map(|(n, _)| n.as_str())
        .collect();
    if !active_consumers.is_empty() {
        return (CellStatus::Linked, active_consumers.join(", "));
    }
    if rec.cells.values().all(|c| c.status == CellStatus::NotInTier)
        && rec.consumers.values().all(|c| c.status == CellStatus::NotInTier)
    {
        return (CellStatus::NotInTier, "—".to_string());
    }
    (CellStatus::Absent, "·".to_string())
}
