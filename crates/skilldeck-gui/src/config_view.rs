//! Human-friendly Config tab: visual mental-model pipeline + interactive skills.toml editor.

use std::collections::BTreeMap;
use std::process::Command;

use gpui::{ClickEvent, Context, FontWeight, SharedString, div, prelude::*, px};

use skilldeck_core::manifest::{ExternalPack, Manifest, RepoSkill};
use skilldeck_core::ops;
use skilldeck_core::scanner::{self, SourceKind};

use crate::theme::{Palette, alpha};
use crate::{HslaColor, SkilldeckView};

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

    pub fn render_config_view(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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

        let current_host = self
            .local
            .as_ref()
            .map(|s| s.host.clone())
            .unwrap_or_else(|| "default".to_string());
        let focus_host_name = self
            .config_focus_host
            .clone()
            .filter(|h| manifest.hosts.contains_key(h))
            .unwrap_or_else(|| current_host.clone());
        let focus_host = manifest.hosts.get(&focus_host_name);

        // Tier breakdown of in-repo skills for mental-model pipeline
        let mut in_repo_by_tier: BTreeMap<String, usize> = BTreeMap::new();
        if let Some(snap) = &self.local {
            for s in &snap.skills {
                if s.source == SourceKind::InRepo {
                    let t = s.tier.clone().unwrap_or_else(|| "other".to_string());
                    *in_repo_by_tier.entry(t).or_insert(0) += 1;
                }
            }
        }
        let in_repo_total: usize = in_repo_by_tier.values().sum();
        let enabled_ext = manifest.external.iter().filter(|e| e.enabled).count();
        let total_ext = manifest.external.len();

        // Compute how many skills flow through the selected host
        let flowing_in_repo: usize = focus_host
            .map(|hc| {
                in_repo_by_tier
                    .iter()
                    .filter(|(t, _)| hc.tier_enabled(t))
                    .map(|(_, c)| *c)
                    .sum()
            })
            .unwrap_or(0);
        let flowing_repo_skills: usize = focus_host
            .map(|hc| {
                manifest
                    .repo_skills
                    .iter()
                    .filter(|rs| hc.tier_enabled(&rs.tier))
                    .count()
            })
            .unwrap_or(0);

        let all_agent_keys: Vec<String> = manifest.agents.keys().cloned().collect();
        let toml_path = self.repo_dir.join("skills.toml");

        div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_row()
            // Left column: visual pipeline + interactive editors
            .child(
                div()
                    .id("config-editor-scroll")
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .overflow_y_scroll()
                    .p(px(16.0))
                    .flex()
                    .flex_col()
                    .gap(px(16.0))
                    // 1. Mental Model Pipeline Banner
                    .child(
                        div()
                            .p(px(14.0))
                            .rounded(px(8.0))
                            .bg(p.surface)
                            .border_1()
                            .border_color(p.border)
                            .flex()
                            .flex_col()
                            .gap(px(10.0))
                            .child(
                                div()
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
                                                    .text_size(px(13.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.text)
                                                    .child("How skills.toml flows"),
                                            )
                                            .child(self.render_badge(
                                                format!("previewing host: {focus_host_name}"),
                                                HslaColor(p.accent),
                                                p,
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .id("toggle-raw-toml")
                                                    .px(px(9.0))
                                                    .py(px(4.0))
                                                    .rounded(px(5.0))
                                                    .cursor_pointer()
                                                    .bg(if self.show_raw_toml {
                                                        alpha(p.accent, 0.2)
                                                    } else {
                                                        p.surface2
                                                    })
                                                    .border_1()
                                                    .border_color(if self.show_raw_toml {
                                                        alpha(p.accent, 0.4)
                                                    } else {
                                                        p.border
                                                    })
                                                    .text_size(px(11.5))
                                                    .text_color(if self.show_raw_toml {
                                                        p.accent
                                                    } else {
                                                        p.muted
                                                    })
                                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                        v.show_raw_toml = !v.show_raw_toml;
                                                        cx.notify();
                                                    }))
                                                    .child(if self.show_raw_toml {
                                                        "Hide Raw TOML"
                                                    } else {
                                                        "Show Raw TOML"
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .id("open-skills-toml")
                                                    .px(px(9.0))
                                                    .py(px(4.0))
                                                    .rounded(px(5.0))
                                                    .cursor_pointer()
                                                    .bg(p.surface2)
                                                    .border_1()
                                                    .border_color(p.border)
                                                    .hover(|s| s.bg(alpha(p.muted, 0.2)))
                                                    .text_size(px(11.5))
                                                    .text_color(p.text)
                                                    .on_click(move |_: &ClickEvent, _, _| {
                                                        #[cfg(target_os = "macos")]
                                                        let _ = Command::new("open").arg(&toml_path).spawn();
                                                        #[cfg(not(target_os = "macos"))]
                                                        let _ = Command::new("xdg-open").arg(&toml_path).spawn();
                                                    })
                                                    .child("Open File"),
                                            ),
                                    ),
                            )
                            // 3-step visual flow cards
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.0))
                                    // Step 1: Sources
                                    .child(
                                        div()
                                            .flex_1()
                                            .p(px(10.0))
                                            .rounded(px(6.0))
                                            .bg(p.surface2)
                                            .border_1()
                                            .border_color(p.border)
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.accent)
                                                    .child("1. SOURCES"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.text)
                                                    .child(format!("• {in_repo_total} in-repo skills (auto-discovered)")),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.text)
                                                    .child(format!(
                                                        "• {} [[repo_skills]] (external git repos)",
                                                        manifest.repo_skills.len()
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.text)
                                                    .child(format!(
                                                        "• {enabled_ext}/{total_ext} [[external]] packs (npx skills)"
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .text_size(px(14.0))
                                            .text_color(p.muted)
                                            .child("→"),
                                    )
                                    // Step 2: Host Policy
                                    .child(
                                        div()
                                            .flex_1()
                                            .p(px(10.0))
                                            .rounded(px(6.0))
                                            .bg(p.surface2)
                                            .border_1()
                                            .border_color(alpha(p.teal, 0.4))
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.teal)
                                                    .child(format!("2. HOST POLICY ({focus_host_name})")),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.text)
                                                    .child(format!(
                                                        "• Tiers: {}",
                                                        focus_host
                                                            .map(|h| if h.tiers.is_empty() {
                                                                "none".to_string()
                                                            } else {
                                                                h.tiers.join(", ")
                                                            })
                                                            .unwrap_or_else(|| "none".to_string())
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.text)
                                                    .child(format!(
                                                        "• Admits {flowing_in_repo} in-repo + {flowing_repo_skills} repo-skills"
                                                    )),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.muted)
                                                    .child(format!(
                                                        "• External packs: {}",
                                                        if focus_host.map(|h| h.external).unwrap_or(false) {
                                                            "enabled"
                                                        } else {
                                                            "disabled"
                                                        }
                                                    )),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .text_size(px(14.0))
                                            .text_color(p.muted)
                                            .child("→"),
                                    )
                                    // Step 3: Targets
                                    .child(
                                        div()
                                            .flex_1()
                                            .p(px(10.0))
                                            .rounded(px(6.0))
                                            .bg(p.surface2)
                                            .border_1()
                                            .border_color(alpha(p.good, 0.35))
                                            .flex()
                                            .flex_col()
                                            .gap(px(4.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(p.good)
                                                    .child("3. TARGETS"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.text)
                                                    .child(format!(
                                                        "• Symlinked agents: {}",
                                                        focus_host
                                                            .map(|h| if h.agents.is_empty() {
                                                                "pull-only (no symlinks)".to_string()
                                                            } else {
                                                                h.agents.join(", ")
                                                            })
                                                            .unwrap_or_else(|| "none".to_string())
                                                    )),
                                            )
                                            .children(
                                                focus_host
                                                    .map(|h| h.consumers.clone())
                                                    .unwrap_or_default()
                                                    .into_iter()
                                                    .map(|c| {
                                                        div()
                                                            .text_size(px(12.0))
                                                            .text_color(p.teal)
                                                            .child(format!(
                                                                "• {} ({}): {}",
                                                                c.name,
                                                                c.kind,
                                                                c.tiers.join(", ")
                                                            ))
                                                    }),
                                            ),
                                    ),
                            ),
                    )
                    // 2. Hosts Section
                    .child(self.render_hosts_section(
                        manifest,
                        &current_host,
                        &focus_host_name,
                        &all_agent_keys,
                        p,
                        cx,
                    ))
                    // 3. Repo-Owned Skills Section
                    .child(self.render_repo_skills_section(manifest, p, cx))
                    // 4. External Packs Section
                    .child(self.render_external_section(manifest, p, cx))
                    // 5. Agent Directory Map
                    .child(self.render_agents_map_section(manifest, p)),
            )
            // Optional Right Column: Live Raw skills.toml preview
            .when(self.show_raw_toml, |el| {
                let raw_text = self
                    .manifest_raw
                    .clone()
                    .unwrap_or_else(|| "(skills.toml not found)".to_string());
                el.child(
                    div()
                        .w(px(390.0))
                        .h_full()
                        .flex()
                        .flex_col()
                        .bg(p.surface)
                        .border_l_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .px(px(14.0))
                                .py(px(10.0))
                                .border_b_1()
                                .border_color(p.border)
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.text)
                                        .child("Live skills.toml"),
                                )
                                .child(
                                    div()
                                        .id("config-sync-btn")
                                        .px(px(9.0))
                                        .py(px(4.0))
                                        .rounded(px(5.0))
                                        .bg(alpha(p.good, 0.16))
                                        .border_1()
                                        .border_color(alpha(p.good, 0.35))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(alpha(p.good, 0.26)))
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.good)
                                        .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                            v.trigger_sync(false, cx);
                                        }))
                                        .child("Apply & Sync"),
                                ),
                        )
                        .child(
                            div()
                                .id("raw-toml-scroll")
                                .flex_1()
                                .overflow_y_scroll()
                                .p(px(12.0))
                                .bg(p.bg)
                                .font_family(self.mono.clone())
                                .text_size(px(11.0))
                                .text_color(p.text)
                                .child(raw_text),
                        ),
                )
            })
            .into_any_element()
    }

    fn render_hosts_section(
        &self,
        manifest: &Manifest,
        current_host: &str,
        focus_host_name: &str,
        all_agent_keys: &[String],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(format!("Hosts & Trust Tiers ({})", manifest.hosts.len())),
                    )
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(p.muted)
                            .child("Click chips to toggle tiers/agents; click card title to preview flow"),
                    ),
            )
            .children(manifest.hosts.iter().map(|(hname, hcfg)| {
                let is_current = hname == current_host;
                let is_focused = hname == focus_host_name;
                let h_click = hname.clone();
                let h_ext = hname.clone();
                let ext_on = hcfg.external;

                div()
                    .p(px(12.0))
                    .rounded(px(7.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(if is_focused { p.accent } else { p.border })
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    // Host header row
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .id(SharedString::from(format!("focus-host-{hname}")))
                                    .cursor_pointer()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                        v.config_focus_host = Some(h_click.clone());
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .text_size(px(13.5))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child(hname.clone()),
                                    )
                                    .when(is_current, |el| {
                                        el.child(self.render_badge("this machine", HslaColor(p.good), p))
                                    })
                                    .when_some(hcfg.match_pattern.clone(), |el, m| {
                                        el.child(
                                            div()
                                                .font_family(self.mono.clone())
                                                .text_size(px(11.0))
                                                .text_color(p.muted)
                                                .child(format!("match: {m}")),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .when_some(hcfg.ssh.clone(), |el, s| {
                                        el.child(
                                            div()
                                                .font_family(self.mono.clone())
                                                .text_size(px(11.0))
                                                .text_color(p.muted)
                                                .child(format!("ssh: {s}")),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("host-ext-{hname}")))
                                            .px(px(8.0))
                                            .py(px(2.5))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if ext_on {
                                                alpha(p.busy, 0.18)
                                            } else {
                                                p.surface2
                                            })
                                            .border_1()
                                            .border_color(if ext_on {
                                                alpha(p.busy, 0.4)
                                            } else {
                                                p.border
                                            })
                                            .text_size(px(11.0))
                                            .text_color(if ext_on { p.busy } else { p.muted })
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
                                            .child(if ext_on {
                                                "external: on"
                                            } else {
                                                "external: off"
                                            }),
                                    ),
                            ),
                    )
                    // Tiers toggle row
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(58.0))
                                    .text_size(px(11.0))
                                    .text_color(p.muted)
                                    .child("Tiers:"),
                            )
                            .children(STANDARD_TIERS.iter().map(|tier| {
                                let enabled = hcfg.tier_enabled(tier);
                                let hn = hname.clone();
                                let tn = (*tier).to_string();
                                div()
                                    .id(SharedString::from(format!("ht-{hname}-{tier}")))
                                    .px(px(8.0))
                                    .py(px(2.5))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .bg(if enabled {
                                        alpha(p.teal, 0.18)
                                    } else {
                                        p.surface2
                                    })
                                    .border_1()
                                    .border_color(if enabled {
                                        alpha(p.teal, 0.45)
                                    } else {
                                        p.border
                                    })
                                    .text_size(px(11.5))
                                    .font_weight(if enabled {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if enabled { p.teal } else { p.muted })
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
                                    .child(if enabled {
                                        format!("✓ {tier}")
                                    } else {
                                        (*tier).to_string()
                                    })
                            })),
                    )
                    // Agents toggle row
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .w(px(58.0))
                                    .text_size(px(11.0))
                                    .text_color(p.muted)
                                    .child("Agents:"),
                            )
                            .children(all_agent_keys.iter().map(|agent| {
                                let enabled = hcfg.agents.iter().any(|a| a == agent);
                                let hn = hname.clone();
                                let an = agent.clone();
                                div()
                                    .id(SharedString::from(format!("ha-{hname}-{agent}")))
                                    .px(px(8.0))
                                    .py(px(2.5))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .bg(if enabled {
                                        alpha(p.accent, 0.18)
                                    } else {
                                        p.surface2
                                    })
                                    .border_1()
                                    .border_color(if enabled {
                                        alpha(p.accent, 0.45)
                                    } else {
                                        p.border
                                    })
                                    .text_size(px(11.5))
                                    .font_weight(if enabled {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if enabled { p.accent } else { p.muted })
                                    .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                        match ops::toggle_host_agent(&v.repo_dir, &hn, &an) {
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
                                    .child(if enabled {
                                        format!("✓ {agent}")
                                    } else {
                                        agent.clone()
                                    })
                            })),
                    )
                    // Extra consumers (if any)
                    .when(!hcfg.consumers.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .w(px(58.0))
                                        .text_size(px(11.0))
                                        .text_color(p.muted)
                                        .child("Bots:"),
                                )
                                .children(hcfg.consumers.iter().map(|c| {
                                    self.render_badge(
                                        format!("{} ({}) → {}", c.name, c.kind, c.tiers.join(", ")),
                                        HslaColor(p.good),
                                        p,
                                    )
                                })),
                        )
                    })
            }))
    }

    fn render_repo_skills_section(
        &self,
        manifest: &Manifest,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(format!(
                                "Repo-Owned Skills — [[repo_skills]] ({})",
                                manifest.repo_skills.len()
                            )),
                    )
                    .child(
                        div()
                            .id("btn-add-repo-skill")
                            .px(px(9.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(alpha(p.teal, 0.16))
                            .border_1()
                            .border_color(alpha(p.teal, 0.38))
                            .cursor_pointer()
                            .hover(|s| s.bg(alpha(p.teal, 0.26)))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.teal)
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
            // Inline Add Repo Skill form
            .when_some(self.add_repo_form.clone(), |el, form| {
                el.child(self.render_add_repo_form(&form, p, cx))
            })
            // Existing repo_skills cards
            .children(manifest.repo_skills.iter().map(|rs| {
                let (_, via) = scanner::resolve_repo_skill_source(rs);
                let confirming = self.confirm_delete.as_deref() == Some(&rs.name);
                let rm_name = rs.name.clone();
                div()
                    .p(px(12.0))
                    .rounded(px(7.0))
                    .bg(p.surface)
                    .border_1()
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
                                    .flex()
                                    .items_center()
                                    .gap(px(8.0))
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child(rs.name.clone()),
                                    )
                                    .child(self.render_badge(via, HslaColor(p.teal), p)),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(5.0))
                                    .children(STANDARD_TIERS.iter().map(|t| {
                                        let active = rs.tier == *t;
                                        let sname = rs.name.clone();
                                        let tname = (*t).to_string();
                                        div()
                                            .id(SharedString::from(format!("rst-{}-{t}", rs.name)))
                                            .px(px(7.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if active {
                                                alpha(p.accent, 0.2)
                                            } else {
                                                p.surface2
                                            })
                                            .border_1()
                                            .border_color(if active {
                                                alpha(p.accent, 0.45)
                                            } else {
                                                p.border
                                            })
                                            .text_size(px(11.0))
                                            .text_color(if active { p.accent } else { p.muted })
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
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if confirming {
                                                alpha(p.bad, 0.24)
                                            } else {
                                                p.surface2
                                            })
                                            .border_1()
                                            .border_color(if confirming {
                                                alpha(p.bad, 0.55)
                                            } else {
                                                p.border
                                            })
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
                    .when_some(rs.repo.clone(), |el, repo| {
                        let sub = rs.path.as_deref().unwrap_or("");
                        el.child(
                            div()
                                .font_family(self.mono.clone())
                                .text_size(px(11.0))
                                .text_color(p.muted)
                                .child(format!("repo: {repo}  path: {sub}")),
                        )
                    })
                    .when_some(rs.local_path.clone(), |el, lp| {
                        el.child(
                            div()
                                .font_family(self.mono.clone())
                                .text_size(px(11.0))
                                .text_color(p.text)
                                .child(format!("local_path: {lp}")),
                        )
                    })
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
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(82.0))
                        .text_size(px(11.5))
                        .text_color(p.muted)
                        .child(label),
                )
                .child(
                    div()
                        .id(id)
                        .flex_1()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(5.0))
                        .bg(p.bg)
                        .border_1()
                        .border_color(if is_focused { p.accent } else { p.border })
                        .cursor_text()
                        .font_family(self.mono.clone())
                        .text_size(px(11.5))
                        .text_color(if val.is_empty() { p.muted } else { p.text })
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
            .p(px(12.0))
            .rounded(px(7.0))
            .bg(p.surface2)
            .border_1()
            .border_color(alpha(p.teal, 0.45))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.teal)
                    .child("New [[repo_skills]] entry (Tab to switch fields, Enter to save)"),
            )
            .child(field_row(
                "f-repo-name",
                "Name",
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
                "Local path",
                &form.local_path,
                "~/projects/repo/skills/my-skill (optional)",
                FormField::RepoLocalPath,
                self.focused_field,
                cx,
            ))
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
                            .child(
                                div()
                                    .w(px(82.0))
                                    .text_size(px(11.5))
                                    .text_color(p.muted)
                                    .child("Tier"),
                            )
                            .children(STANDARD_TIERS.iter().map(|t| {
                                let active = form.tier == *t;
                                let tn = (*t).to_string();
                                div()
                                    .id(SharedString::from(format!("new-tier-{t}")))
                                    .px(px(8.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .bg(if active { alpha(p.accent, 0.2) } else { p.bg })
                                    .border_1()
                                    .border_color(if active { p.accent } else { p.border })
                                    .text_size(px(11.0))
                                    .text_color(if active { p.accent } else { p.muted })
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
                            .px(px(12.0))
                            .py(px(5.0))
                            .rounded(px(5.0))
                            .bg(alpha(p.good, 0.2))
                            .border_1()
                            .border_color(alpha(p.good, 0.45))
                            .cursor_pointer()
                            .text_size(px(12.0))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.good)
                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                v.submit_active_form(cx);
                            }))
                            .child("Save to skills.toml"),
                    ),
            )
    }

    fn render_external_section(
        &self,
        manifest: &Manifest,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(format!(
                                "External 3rd-Party Packs — [[external]] ({})",
                                manifest.external.len()
                            )),
                    )
                    .child(
                        div()
                            .id("btn-add-ext")
                            .px(px(9.0))
                            .py(px(4.0))
                            .rounded(px(5.0))
                            .bg(alpha(p.busy, 0.16))
                            .border_1()
                            .border_color(alpha(p.busy, 0.38))
                            .cursor_pointer()
                            .hover(|s| s.bg(alpha(p.busy, 0.26)))
                            .text_size(px(11.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.busy)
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
            // Inline Add External Pack form
            .when_some(self.add_ext_form.clone(), |el, form| {
                let is_focused = self.focused_field == Some(FormField::ExternalSource);
                el.child(
                    div()
                        .p(px(10.0))
                        .rounded(px(7.0))
                        .bg(p.surface2)
                        .border_1()
                        .border_color(alpha(p.busy, 0.45))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .id("f-ext-source")
                                .flex_1()
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(5.0))
                                .bg(p.bg)
                                .border_1()
                                .border_color(if is_focused { p.accent } else { p.border })
                                .cursor_text()
                                .font_family(self.mono.clone())
                                .text_size(px(12.0))
                                .text_color(if form.source.is_empty() {
                                    p.muted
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
                                .px(px(12.0))
                                .py(px(5.0))
                                .rounded(px(5.0))
                                .bg(alpha(p.good, 0.2))
                                .border_1()
                                .border_color(alpha(p.good, 0.45))
                                .cursor_pointer()
                                .text_size(px(12.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(p.good)
                                .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                    v.submit_active_form(cx);
                                }))
                                .child("Save"),
                        ),
                )
            })
            // External pack list
            .child(
                div()
                    .rounded(px(7.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .children(manifest.external.iter().map(|pack| {
                        let src_toggle = pack.source.clone();
                        let src_rm = pack.source.clone();
                        let confirming = self.confirm_delete.as_deref() == Some(&pack.source);
                        div()
                            .px(px(12.0))
                            .py(px(8.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.55))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .font_family(self.mono.clone())
                                    .text_size(px(12.0))
                                    .text_color(if pack.enabled { p.text } else { p.muted })
                                    .child(pack.source.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("ext-en-{}", pack.source)))
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if pack.enabled {
                                                alpha(p.good, 0.16)
                                            } else {
                                                p.surface2
                                            })
                                            .border_1()
                                            .border_color(if pack.enabled {
                                                alpha(p.good, 0.4)
                                            } else {
                                                p.border
                                            })
                                            .text_size(px(11.0))
                                            .text_color(if pack.enabled { p.good } else { p.muted })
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
                                            .child(if pack.enabled {
                                                "enabled"
                                            } else {
                                                "disabled"
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!("rm-ext-{}", pack.source)))
                                            .px(px(8.0))
                                            .py(px(2.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .bg(if confirming {
                                                alpha(p.bad, 0.24)
                                            } else {
                                                p.surface2
                                            })
                                            .border_1()
                                            .border_color(if confirming {
                                                alpha(p.bad, 0.55)
                                            } else {
                                                p.border
                                            })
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

    fn render_agents_map_section(&self, manifest: &Manifest, p: Palette) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .text_size(px(12.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(format!("Agent Target Directories — [agents] ({})", manifest.agents.len())),
            )
            .child(
                div()
                    .rounded(px(7.0))
                    .bg(p.surface)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .flex_col()
                    .children(manifest.agents.iter().map(|(k, v)| {
                        div()
                            .px(px(12.0))
                            .py(px(7.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.5))
                            .flex()
                            .items_center()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .w(px(90.0))
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(p.accent)
                                    .child(k.clone()),
                            )
                            .child(
                                div()
                                    .font_family(self.mono.clone())
                                    .text_size(px(12.0))
                                    .text_color(p.text)
                                    .child(v.clone()),
                            )
                    })),
            )
    }
}
