//! Screen 3: Configuration (Guided Manifest Editor) + Screen 4: Raw skills.toml viewer.

use std::process::Command;

use gpui::{ClickEvent, Context, FontWeight, SharedString, div, prelude::*, px};

use skilldeck_core::manifest::{ExternalPack, Manifest, RepoSkill};
use skilldeck_core::ops;
use skilldeck_core::paths;
use skilldeck_core::scanner;

use crate::theme::{Palette, alpha};
use crate::{ConfigSection, NavPage, SkilldeckView};

pub const STANDARD_TIERS: [&str; 3] = ["common", "personal", "local-only"];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FormField {
    RepoName,
    RepoUrl,
    RepoPath,
    RepoLocalPath,
    ExternalSource,
}

#[derive(Clone, Debug)]
pub struct AddRepoForm {
    pub name: String,
    pub tier: String,
    pub repo_url: String,
    pub subpath: String,
    pub local_path: String,
}

impl Default for AddRepoForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            tier: "common".to_string(),
            repo_url: String::new(),
            subpath: String::new(),
            local_path: String::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct AddExternalForm {
    pub source: String,
}

impl SkilldeckView {
    pub fn active_form_field_mut(&mut self) -> Option<&mut String> {
        match self.focused_field? {
            FormField::RepoName => self.add_repo_form.as_mut().map(|f| &mut f.name),
            FormField::RepoUrl => self.add_repo_form.as_mut().map(|f| &mut f.repo_url),
            FormField::RepoPath => self.add_repo_form.as_mut().map(|f| &mut f.subpath),
            FormField::RepoLocalPath => self.add_repo_form.as_mut().map(|f| &mut f.local_path),
            FormField::ExternalSource => self.add_ext_form.as_mut().map(|f| &mut f.source),
        }
    }

    pub fn cycle_form_field(&mut self) {
        if self.add_repo_form.is_some() {
            self.focused_field = Some(match self.focused_field {
                Some(FormField::RepoName) => FormField::RepoUrl,
                Some(FormField::RepoUrl) => FormField::RepoPath,
                Some(FormField::RepoPath) => FormField::RepoLocalPath,
                _ => FormField::RepoName,
            });
        } else if self.add_ext_form.is_some() {
            self.focused_field = Some(FormField::ExternalSource);
        }
    }

    pub fn submit_active_form(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = self.add_repo_form.clone() {
            let entry = RepoSkill {
                name: form.name.trim().to_string(),
                tier: form.tier.clone(),
                repo: if form.repo_url.trim().is_empty() {
                    None
                } else {
                    Some(form.repo_url.trim().to_string())
                },
                path: if form.subpath.trim().is_empty() {
                    None
                } else {
                    Some(form.subpath.trim().to_string())
                },
                branch: None,
                local_path: if form.local_path.trim().is_empty() {
                    None
                } else {
                    Some(form.local_path.trim().to_string())
                },
            };
            match ops::add_repo_skill(&self.repo_dir, entry) {
                Ok(m) => {
                    self.add_repo_form = None;
                    self.focused_field = None;
                    self.flash = Some((true, format!("{} — click Apply & Sync to link", m.detail)));
                    self.reload_manifest_and_refresh(cx);
                }
                Err(e) => {
                    self.flash = Some((false, format!("{e:#}")));
                    cx.notify();
                }
            }
        } else if let Some(form) = self.add_ext_form.clone() {
            let pack = ExternalPack {
                source: form.source.trim().to_string(),
                enabled: true,
                tiers: Vec::new(),
            };
            match ops::add_external_pack(&self.repo_dir, pack) {
                Ok(m) => {
                    self.add_ext_form = None;
                    self.focused_field = None;
                    self.flash = Some((true, m.detail));
                    self.reload_manifest_and_refresh(cx);
                }
                Err(e) => {
                    self.flash = Some((false, format!("{e:#}")));
                    cx.notify();
                }
            }
        }
    }

    pub fn reload_manifest_and_refresh(&mut self, cx: &mut Context<Self>) {
        self.manifest = Manifest::load(&self.repo_dir).ok();
        self.manifest_raw = std::fs::read_to_string(self.repo_dir.join("skills.toml")).ok();
        self.refresh(cx);
    }

    fn render_switch(&self, on: bool, p: Palette) -> impl IntoElement + use<> {
        div()
            .w(px(34.0))
            .h(px(19.0))
            .p(px(2.0))
            .rounded_full()
            .bg(if on { p.accent_solid } else { p.surface_hover })
            .border_1()
            .border_color(if on { p.accent } else { p.border })
            .flex()
            .items_center()
            .when(on, |el| el.justify_end())
            .child(
                div()
                    .w(px(13.0))
                    .h(px(13.0))
                    .rounded_full()
                    .bg(if on { p.accent_text } else { p.muted }),
            )
    }

    fn helper_callout(&self, text: &str, p: Palette) -> impl IntoElement + use<> {
        div()
            .w_full()
            .min_w_0()
            .px(px(14.0))
            .py(px(11.0))
            .rounded(px(8.0))
            .bg(p.sidebar)
            .border_1()
            .border_color(p.border)
            .flex()
            .items_start()
            .gap(px(10.0))
            .child(
                div()
                    .mt(px(1.0))
                    .w(px(18.0))
                    .h(px(18.0))
                    .flex_shrink_0()
                    .rounded_full()
                    .border_1()
                    .border_color(p.muted)
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(10.5))
                    .text_color(p.muted)
                    .child("i"),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(12.5))
                    .line_height(px(18.0))
                    .text_color(p.muted)
                    .child(text.to_string()),
            )
    }

    /// Screen 3: Configuration — Guided Manifest Editor
    pub(crate) fn render_config_page(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(manifest) = &self.manifest else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .child("Loading skills.toml…")
                .into_any_element();
        };

        let section = self.config_section;
        let current_host = self
            .local
            .as_ref()
            .map(|s| s.host.clone())
            .unwrap_or_else(|| "default".to_string());
        let all_agent_keys: Vec<String> = manifest.agents.keys().cloned().collect();

        div()
            .id("config-page-scroll")
            .flex_1()
            .w_full()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .px(px(36.0))
            .py(px(28.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(860.0))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(20.0))
                    // Header
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap(px(16.0))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(22.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child("Configuration"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(p.muted)
                                            .child("Edit how skills.toml routes skill sources to your machines and AI runtimes."),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .id("cfg-view-raw")
                                            .px(px(11.0))
                                            .py(px(6.0))
                                            .rounded(px(6.0))
                                            .bg(p.card)
                                            .border_1()
                                            .border_color(p.border)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(p.surface_hover))
                                            .text_size(px(12.0))
                                            .text_color(p.text)
                                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                v.nav_page = NavPage::RawToml;
                                                cx.notify();
                                            }))
                                            .child("View Raw TOML"),
                                    )
                                    .child(
                                        div()
                                            .id("cfg-apply-sync")
                                            .px(px(12.0))
                                            .py(px(6.0))
                                            .rounded(px(6.0))
                                            .bg(p.accent_solid)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(p.accent))
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(p.accent_text)
                                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                v.trigger_sync(false, cx);
                                            }))
                                            .child(if self.syncing {
                                                "Syncing…"
                                            } else {
                                                "Apply & Sync"
                                            }),
                                    ),
                            ),
                    )
                    // Horizontal underline sub-tabs (strictly Config sub-sections)
                    .child(
                        div()
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .gap(px(22.0))
                            .children(
                                [
                                    (ConfigSection::Machines, "Machines & Rules"),
                                    (ConfigSection::RepoSkills, "Repo-Linked Skills"),
                                    (ConfigSection::ExternalPacks, "External Packs"),
                                    (ConfigSection::AgentPaths, "Agent Paths"),
                                ]
                                .into_iter()
                                .map(|(sec, label)| {
                                    let active = section == sec;
                                    div()
                                        .id(SharedString::from(format!("csec-{label}")))
                                        .pb(px(10.0))
                                        .border_b_2()
                                        .border_color(if active {
                                            p.accent
                                        } else {
                                            alpha(p.canvas, 0.0)
                                        })
                                        .cursor_pointer()
                                        .text_size(px(13.0))
                                        .font_weight(if active {
                                            FontWeight::MEDIUM
                                        } else {
                                            FontWeight::NORMAL
                                        })
                                        .text_color(if active { p.text } else { p.muted })
                                        .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                            v.config_section = sec;
                                            v.confirm_delete = None;
                                            cx.notify();
                                        }))
                                        .child(label)
                                }),
                            ),
                    )
                    // Active sub-section content
                    .child(match section {
                        ConfigSection::Machines => self
                            .render_machines_subtab(manifest, &current_host, &all_agent_keys, p, cx)
                            .into_any_element(),
                        ConfigSection::RepoSkills => self
                            .render_repo_skills_subtab(manifest, p, cx)
                            .into_any_element(),
                        ConfigSection::ExternalPacks => self
                            .render_external_subtab(manifest, p, cx)
                            .into_any_element(),
                        ConfigSection::AgentPaths => {
                            self.render_agents_subtab(manifest, p).into_any_element()
                        }
                    }),
            )
            .into_any_element()
    }

    fn render_machines_subtab(
        &self,
        manifest: &Manifest,
        current_host: &str,
        all_agent_keys: &[String],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(16.0))
            .child(self.helper_callout(
                "Each machine matches by hostname, selects which trust tiers it is allowed to receive, and chooses which local coding agents get symlinked. Changes save to skills.toml — commit & push to propagate to other machines.",
                p,
            ))
            .children(manifest.hosts.iter().map(|(hname, hcfg)| {
                let is_current = hname == current_host;
                let h_ext = hname.clone();
                let ext_on = hcfg.external;
                let match_str = hcfg.match_pattern.as_deref().unwrap_or("*");
                let ssh_str = hcfg.ssh.as_deref().unwrap_or("local (no SSH)");

                div()
                    .w_full()
                    .min_w_0()
                    .rounded(px(10.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(if self.config_focus_host.as_deref() == Some(hname.as_str()) {
                        p.accent
                    } else {
                        p.border
                    })
                    .flex()
                    .flex_col()
                    // Row 0: Machine title + status badge
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(12.0))
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(14.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(hname.clone()),
                            )
                            .child(
                                div()
                                    .px(px(9.0))
                                    .py(px(3.0))
                                    .rounded(px(5.0))
                                    .bg(p.canvas)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .w(px(6.0))
                                            .h(px(6.0))
                                            .rounded_full()
                                            .bg(if is_current {
                                                p.good
                                            } else if hcfg.ssh.is_some() {
                                                p.accent
                                            } else {
                                                p.subtle
                                            }),
                                    )
                                    .child(
                                        div()
                                            .font_family(self.mono.clone())
                                            .text_size(px(11.0))
                                            .text_color(p.muted)
                                            .child(if is_current {
                                                "Active · This machine"
                                            } else if hcfg.ssh.is_some() {
                                                "SSH Peer"
                                            } else {
                                                "Git-only Profile"
                                            }),
                                    ),
                            ),
                    )
                    // Row 1: Hostname Match & SSH Target
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(11.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.7))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(12.5))
                                    .text_color(p.muted)
                                    .child("Hostname Match & SSH Target"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(5.0))
                                            .bg(p.canvas)
                                            .border_1()
                                            .border_color(p.border)
                                            .font_family(self.mono.clone())
                                            .text_size(px(11.5))
                                            .text_color(p.text)
                                            .child(match_str.to_string()),
                                    )
                                    .child(div().text_size(px(11.5)).text_color(p.subtle).child("/"))
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(5.0))
                                            .bg(p.canvas)
                                            .border_1()
                                            .border_color(p.border)
                                            .font_family(self.mono.clone())
                                            .text_size(px(11.5))
                                            .text_color(p.muted)
                                            .child(ssh_str.to_string()),
                                    ),
                            ),
                    )
                    // Row 2: Allowed Trust Tiers
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(11.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.7))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(p.muted)
                                    .child("Allowed Trust Tiers"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .children(STANDARD_TIERS.iter().map(|tier| {
                                        let enabled = hcfg.tier_enabled(tier);
                                        let hn = hname.clone();
                                        let tn = (*tier).to_string();
                                        div()
                                            .id(SharedString::from(format!("ht-{hname}-{tier}")))
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .cursor_pointer()
                                            .bg(if enabled { p.accent_solid } else { p.canvas })
                                            .border_1()
                                            .border_color(if enabled { p.accent } else { p.border })
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if enabled {
                                                p.accent_text
                                            } else {
                                                p.muted
                                            })
                                            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                                match ops::toggle_host_tier(&v.repo_dir, &hn, &tn) {
                                                    Ok(m) => {
                                                        v.flash = Some((true, m.detail));
                                                        v.reload_manifest_and_refresh(cx);
                                                    }
                                                    Err(e) => {
                                                        v.flash = Some((false, format!("{e:#}")));
                                                        cx.notify();
                                                    }
                                                }
                                            }))
                                            .child(*tier)
                                    })),
                            ),
                    )
                    // Row 3: Target Coding Agents
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(11.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.7))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(p.muted)
                                    .child("Target Coding Agents"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(6.0))
                                    .children(all_agent_keys.iter().map(|agent| {
                                        let enabled = hcfg.agents.iter().any(|a| a == agent);
                                        let hn = hname.clone();
                                        let an = agent.clone();
                                        div()
                                            .id(SharedString::from(format!("ha-{hname}-{agent}")))
                                            .px(px(10.0))
                                            .py(px(4.0))
                                            .rounded(px(5.0))
                                            .cursor_pointer()
                                            .bg(if enabled { p.accent_solid } else { p.canvas })
                                            .border_1()
                                            .border_color(if enabled { p.accent } else { p.border })
                                            .text_size(px(11.5))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if enabled {
                                                p.accent_text
                                            } else {
                                                p.muted
                                            })
                                            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                                match ops::toggle_host_agent(&v.repo_dir, &hn, &an)
                                                {
                                                    Ok(m) => {
                                                        v.flash = Some((true, m.detail));
                                                        v.reload_manifest_and_refresh(cx);
                                                    }
                                                    Err(e) => {
                                                        v.flash = Some((false, format!("{e:#}")));
                                                        cx.notify();
                                                    }
                                                }
                                            }))
                                            .child(agent.clone())
                                    })),
                            ),
                    )
                    // Row 4: Mounted Bots (when configured)
                    .when(!hcfg.consumers.is_empty(), |el| {
                        el.child(
                            div()
                                .px(px(16.0))
                                .py(px(11.0))
                                .border_b_1()
                                .border_color(alpha(p.border, 0.7))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(12.0))
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(12.5))
                                        .text_color(p.muted)
                                        .child("Mounted Bots"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_center()
                                        .justify_end()
                                        .gap(px(6.0))
                                        .children(hcfg.consumers.iter().map(|c| {
                                            div()
                                                .px(px(9.0))
                                                .py(px(3.0))
                                                .rounded(px(5.0))
                                                .bg(p.canvas)
                                                .border_1()
                                                .border_color(p.border)
                                                .font_family(self.mono.clone())
                                                .text_size(px(11.5))
                                                .text_color(p.text)
                                                .child(format!(
                                                    "{} ({}) · {}",
                                                    c.name,
                                                    c.kind,
                                                    c.tiers.join(", ")
                                                ))
                                        })),
                                ),
                        )
                    })
                    // Row 5: External Packs toggle switch
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(11.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(p.muted)
                                    .child("External Packs (npx skills)"),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("host-ext-{hname}")))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                        match ops::toggle_host_external(&v.repo_dir, &h_ext) {
                                            Ok(m) => {
                                                v.flash = Some((true, m.detail));
                                                v.reload_manifest_and_refresh(cx);
                                            }
                                            Err(e) => {
                                                v.flash = Some((false, format!("{e:#}")));
                                                cx.notify();
                                            }
                                        }
                                    }))
                                    .child(self.render_switch(ext_on, p)),
                            ),
                    )
            }))
    }

    fn render_repo_skills_subtab(
        &self,
        manifest: &Manifest,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(self.helper_callout(
                "Repo-linked skills keep their source of truth in another Git repository. If local_path exists on a machine, skilldeck links directly to it; otherwise it sparse-clones just that subfolder into ~/.cache/skilldeck/repos/.",
                p,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text)
                            .child(format!("{} configured", manifest.repo_skills.len())),
                    )
                    .child(
                        div()
                            .id("btn-add-repo-skill")
                            .px(px(11.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(p.accent_solid)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.accent))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.accent_text)
                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                if v.add_repo_form.is_some() {
                                    v.add_repo_form = None;
                                    v.focused_field = None;
                                } else {
                                    v.add_ext_form = None;
                                    v.add_repo_form = Some(AddRepoForm::default());
                                    v.focused_field = Some(FormField::RepoName);
                                }
                                cx.notify();
                            }))
                            .child(if self.add_repo_form.is_some() {
                                "Cancel"
                            } else {
                                "+ Add Repo Skill"
                            }),
                    ),
            )
            .when_some(self.add_repo_form.clone(), |el, form| {
                el.child(self.render_add_repo_form(&form, p, cx))
            })
            .children(manifest.repo_skills.iter().map(|rs| {
                let (_, via) = scanner::resolve_repo_skill_source(rs);
                let confirming = self.confirm_delete.as_deref() == Some(&rs.name);
                let rm_name = rs.name.clone();
                div()
                    .w_full()
                    .min_w_0()
                    .rounded(px(10.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px(px(16.0))
                            .py(px(12.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.7))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(
                                        div()
                                            .text_size(px(14.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child(rs.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .bg(alpha(p.good, 0.12))
                                            .border_1()
                                            .border_color(alpha(p.good, 0.3))
                                            .font_family(self.mono.clone())
                                            .text_size(px(10.5))
                                            .text_color(p.good)
                                            .child(via),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .children(STANDARD_TIERS.iter().map(|t| {
                                        let active = rs.tier == *t;
                                        let sname = rs.name.clone();
                                        let tname = (*t).to_string();
                                        div()
                                            .id(SharedString::from(format!("rst-{}-{t}", rs.name)))
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if active { p.accent_solid } else { p.canvas })
                                            .border_1()
                                            .border_color(if active { p.accent } else { p.border })
                                            .text_size(px(11.0))
                                            .text_color(if active { p.accent_text } else { p.muted })
                                            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                                match ops::set_skill_tier(&v.repo_dir, &sname, &tname)
                                                {
                                                    Ok(m) => {
                                                        v.flash = Some((true, m.detail));
                                                        v.reload_manifest_and_refresh(cx);
                                                    }
                                                    Err(e) => {
                                                        v.flash = Some((false, format!("{e:#}")));
                                                        cx.notify();
                                                    }
                                                }
                                            }))
                                            .child(*t)
                                    }))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("rm-rs-{}", rs.name)))
                                            .ml(px(6.0))
                                            .px(px(9.0))
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if confirming {
                                                alpha(p.bad, 0.2)
                                            } else {
                                                p.canvas
                                            })
                                            .border_1()
                                            .border_color(if confirming { p.bad } else { p.border })
                                            .text_size(px(11.0))
                                            .text_color(if confirming { p.bad } else { p.muted })
                                            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                                if v.confirm_delete.as_deref() == Some(&rm_name) {
                                                    v.confirm_delete = None;
                                                    match ops::remove_entry(&v.repo_dir, &rm_name) {
                                                        Ok(m) => {
                                                            v.flash = Some((true, m.detail));
                                                            v.reload_manifest_and_refresh(cx);
                                                        }
                                                        Err(e) => {
                                                            v.flash =
                                                                Some((false, format!("{e:#}")));
                                                            cx.notify();
                                                        }
                                                    }
                                                } else {
                                                    v.confirm_delete = Some(rm_name.clone());
                                                    cx.notify();
                                                }
                                            }))
                                            .child(if confirming { "Confirm?" } else { "Remove" }),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .px(px(16.0))
                            .py(px(10.0))
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .when_some(rs.repo.clone(), |el, repo| {
                                let sub = rs.path.as_deref().unwrap_or("");
                                el.child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .font_family(self.mono.clone())
                                        .text_size(px(11.5))
                                        .text_color(p.muted)
                                        .child(format!("Git: {repo}  ·  Path: {sub}")),
                                )
                            })
                            .when_some(rs.local_path.clone(), |el, lp| {
                                el.child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .font_family(self.mono.clone())
                                        .text_size(px(11.5))
                                        .text_color(p.text)
                                        .child(format!("Local override: {lp}")),
                                )
                            }),
                    )
            }))
    }

    fn render_add_repo_form(
        &self,
        form: &AddRepoForm,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let field_row = |id: &'static str,
                         label: &'static str,
                         val: &str,
                         placeholder: &'static str,
                         field: FormField,
                         focused: Option<FormField>,
                         cx: &mut Context<Self>| {
            let is_focused = focused == Some(field);
            div()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(90.0))
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child(label),
                )
                .child(
                    div()
                        .id(id)
                        .flex_1()
                        .px(px(10.0))
                        .py(px(6.0))
                        .rounded(px(6.0))
                        .bg(p.canvas)
                        .border_1()
                        .border_color(if is_focused { p.accent } else { p.border })
                        .cursor_text()
                        .font_family(self.mono.clone())
                        .text_size(px(12.0))
                        .text_color(if val.is_empty() { p.subtle } else { p.text })
                        .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                            v.focused_field = Some(field);
                            cx.notify();
                        }))
                        .child(if val.is_empty() {
                            placeholder.to_string()
                        } else if is_focused {
                            format!("{val}▏")
                        } else {
                            val.to_string()
                        }),
                )
        };

        div()
            .p(px(16.0))
            .rounded(px(10.0))
            .bg(p.card)
            .border_1()
            .border_color(p.accent)
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child("Add Repo-Linked Skill (Tab switches fields · Enter saves)"),
            )
            .child(field_row(
                "f-repo-name",
                "Skill Name",
                &form.name,
                "my-skill",
                FormField::RepoName,
                self.focused_field,
                cx,
            ))
            .child(field_row(
                "f-repo-url",
                "Git URL",
                &form.repo_url,
                "git@github.com:org/repo.git",
                FormField::RepoUrl,
                self.focused_field,
                cx,
            ))
            .child(field_row(
                "f-repo-path",
                "Subpath",
                &form.subpath,
                "skills/my-skill",
                FormField::RepoPath,
                self.focused_field,
                cx,
            ))
            .child(field_row(
                "f-repo-local",
                "Local Path",
                &form.local_path,
                "~/projects/repo/skills/my-skill (optional)",
                FormField::RepoLocalPath,
                self.focused_field,
                cx,
            ))
            .child(
                div()
                    .pt(px(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(90.0))
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .child("Trust Tier"),
                            )
                            .children(STANDARD_TIERS.iter().map(|t| {
                                let active = form.tier == *t;
                                let tn = (*t).to_string();
                                div()
                                    .id(SharedString::from(format!("new-tier-{t}")))
                                    .px(px(9.0))
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(if active { p.accent_solid } else { p.canvas })
                                    .border_1()
                                    .border_color(if active { p.accent } else { p.border })
                                    .text_size(px(11.5))
                                    .text_color(if active { p.accent_text } else { p.muted })
                                    .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                        if let Some(f) = &mut v.add_repo_form {
                                            f.tier = tn.clone();
                                        }
                                        cx.notify();
                                    }))
                                    .child(*t)
                            })),
                    )
                    .child(
                        div()
                            .id("save-repo-skill")
                            .px(px(14.0))
                            .py(px(6.0))
                            .rounded(px(6.0))
                            .bg(p.accent_solid)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.accent))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.accent_text)
                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                v.submit_active_form(cx);
                            }))
                            .child("Save to skills.toml"),
                    ),
            )
    }

    fn render_external_subtab(
        &self,
        manifest: &Manifest,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(self.helper_callout(
                "External packs are third-party GitHub skill collections installed globally via `npx skills` on machines where External Packs is enabled. Toggle any pack off to skip it without losing the entry.",
                p,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text)
                            .child(format!("{} packs declared", manifest.external.len())),
                    )
                    .child(
                        div()
                            .id("btn-add-ext")
                            .px(px(11.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(p.accent_solid)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.accent))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.accent_text)
                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                if v.add_ext_form.is_some() {
                                    v.add_ext_form = None;
                                    v.focused_field = None;
                                } else {
                                    v.add_repo_form = None;
                                    v.add_ext_form = Some(AddExternalForm::default());
                                    v.focused_field = Some(FormField::ExternalSource);
                                }
                                cx.notify();
                            }))
                            .child(if self.add_ext_form.is_some() {
                                "Cancel"
                            } else {
                                "+ Add External Pack"
                            }),
                    ),
            )
            .when_some(self.add_ext_form.clone(), |el, form| {
                let is_focused = self.focused_field == Some(FormField::ExternalSource);
                el.child(
                    div()
                        .p(px(12.0))
                        .rounded(px(8.0))
                        .bg(p.card)
                        .border_1()
                        .border_color(p.accent)
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .child(
                            div()
                                .id("f-ext-source")
                                .flex_1()
                                .px(px(10.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(p.canvas)
                                .border_1()
                                .border_color(if is_focused { p.accent } else { p.border })
                                .cursor_text()
                                .font_family(self.mono.clone())
                                .text_size(px(12.0))
                                .text_color(if form.source.is_empty() {
                                    p.subtle
                                } else {
                                    p.text
                                })
                                .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                    v.focused_field = Some(FormField::ExternalSource);
                                    cx.notify();
                                }))
                                .child(if form.source.is_empty() {
                                    "owner/repo (e.g. vercel-labs/skills)".to_string()
                                } else if is_focused {
                                    format!("{}▏", form.source)
                                } else {
                                    form.source
                                }),
                        )
                        .child(
                            div()
                                .id("save-ext-pack")
                                .px(px(14.0))
                                .py(px(6.0))
                                .rounded(px(6.0))
                                .bg(p.accent_solid)
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.accent_text)
                                .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                    v.submit_active_form(cx);
                                }))
                                .child("Save"),
                        ),
                )
            })
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .rounded(px(10.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .children(manifest.external.iter().map(|pack| {
                        let src_toggle = pack.source.clone();
                        let src_rm = pack.source.clone();
                        let confirming = self.confirm_delete.as_deref() == Some(&pack.source);
                        div()
                            .px(px(16.0))
                            .py(px(11.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.7))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .font_family(self.mono.clone())
                                    .text_size(px(12.5))
                                    .text_color(if pack.enabled { p.text } else { p.subtle })
                                    .child(pack.source.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.0))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("ext-en-{}", pack.source)))
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                                match ops::toggle_external_pack_enabled(
                                                    &v.repo_dir,
                                                    &src_toggle,
                                                ) {
                                                    Ok(m) => {
                                                        v.flash = Some((true, m.detail));
                                                        v.reload_manifest_and_refresh(cx);
                                                    }
                                                    Err(e) => {
                                                        v.flash = Some((false, format!("{e:#}")));
                                                        cx.notify();
                                                    }
                                                }
                                            }))
                                            .child(self.render_switch(pack.enabled, p)),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("rm-ext-{}", pack.source)))
                                            .px(px(8.0))
                                            .py(px(3.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if confirming {
                                                alpha(p.bad, 0.2)
                                            } else {
                                                p.canvas
                                            })
                                            .border_1()
                                            .border_color(if confirming { p.bad } else { p.border })
                                            .text_size(px(11.0))
                                            .text_color(if confirming { p.bad } else { p.muted })
                                            .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                                if v.confirm_delete.as_deref() == Some(&src_rm) {
                                                    v.confirm_delete = None;
                                                    match ops::remove_entry(&v.repo_dir, &src_rm) {
                                                        Ok(m) => {
                                                            v.flash = Some((true, m.detail));
                                                            v.reload_manifest_and_refresh(cx);
                                                        }
                                                        Err(e) => {
                                                            v.flash =
                                                                Some((false, format!("{e:#}")));
                                                            cx.notify();
                                                        }
                                                    }
                                                } else {
                                                    v.confirm_delete = Some(src_rm.clone());
                                                    cx.notify();
                                                }
                                            }))
                                            .child(if confirming { "Confirm?" } else { "Remove" }),
                                    ),
                            )
                    })),
            )
    }

    fn render_agents_subtab(&self, manifest: &Manifest, p: Palette) -> impl IntoElement {
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .child(self.helper_callout(
                "Maps each short agent name used in [hosts.*].agents to the directory on disk where that AI coding tool reads user-level skills. Symlinks are created using $HOME on each OS.",
                p,
            ))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .rounded(px(10.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .children(manifest.agents.iter().map(|(k, v)| {
                        div()
                            .px(px(16.0))
                            .py(px(12.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.7))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.text)
                                    .child(k.clone()),
                            )
                            .child(
                                div()
                                    .px(px(10.0))
                                    .py(px(4.0))
                                    .rounded(px(5.0))
                                    .bg(p.canvas)
                                    .border_1()
                                    .border_color(p.border)
                                    .font_family(self.mono.clone())
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .child(v.clone()),
                            )
                    })),
            )
    }

    /// Screen 4: Dedicated Raw skills.toml page
    pub(crate) fn render_raw_toml_page(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let toml_path = self.repo_dir.join("skills.toml");
        let path_display = paths::contract_tilde(&toml_path);
        let raw_text = self
            .manifest_raw
            .clone()
            .unwrap_or_else(|| "(skills.toml not found)".to_string());

        div()
            .flex_1()
            .w_full()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .px(px(36.0))
            .py(px(28.0))
            .gap(px(16.0))
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .child(
                                div()
                                    .text_size(px(22.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child("Raw skills.toml"),
                            )
                            .child(
                                div()
                                    .font_family(self.mono.clone())
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .child(path_display),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .child(
                                div()
                                    .id("raw-open-editor")
                                    .px(px(11.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.surface_hover))
                                    .text_size(px(12.0))
                                    .text_color(p.text)
                                    .on_click(move |_: &ClickEvent, _, _| {
                                        #[cfg(target_os = "macos")]
                                        let _ = Command::new("open").arg(&toml_path).spawn();
                                        #[cfg(not(target_os = "macos"))]
                                        let _ = Command::new("xdg-open").arg(&toml_path).spawn();
                                    })
                                    .child("Open in Editor"),
                            )
                            .child(
                                div()
                                    .id("raw-back-cfg")
                                    .px(px(11.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.surface_hover))
                                    .text_size(px(12.0))
                                    .text_color(p.text)
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                        v.nav_page = NavPage::Configuration;
                                        cx.notify();
                                    }))
                                    .child("Guided Editor"),
                            )
                            .child(
                                div()
                                    .id("raw-apply-sync")
                                    .px(px(12.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(p.accent_solid)
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.accent))
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.accent_text)
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                        v.trigger_sync(false, cx);
                                    }))
                                    .child("Apply & Sync"),
                            ),
                    ),
            )
            .child(
                div()
                    .id("raw-toml-page-scroll")
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .overflow_scroll()
                    .p(px(18.0))
                    .rounded(px(10.0))
                    .bg(p.card)
                    .border_1()
                    .border_color(p.border)
                    .font_family(self.mono.clone())
                    .text_size(px(12.0))
                    .line_height(px(19.0))
                    .text_color(p.text)
                    .child(raw_text),
            )
    }
}
