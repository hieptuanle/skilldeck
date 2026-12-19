//! Screen 1: Overview — How skilldeck Works (3-stage sync topology + 2x2 Key Concepts).

use std::collections::BTreeSet;

use gpui::{ClickEvent, Context, FontWeight, SharedString, div, prelude::*, px};

use skilldeck_core::paths;
use skilldeck_core::scanner::SourceKind;

use crate::theme::{Palette, alpha};
use crate::{ConfigSection, NavPage, SkilldeckView};

impl SkilldeckView {
    pub(crate) fn render_overview_page(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(manifest) = &self.manifest else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .child("Loading workspace topology…")
                .into_any_element();
        };

        let local_host = self
            .local
            .as_ref()
            .map(|s| s.host.clone())
            .unwrap_or_else(|| "this host".to_string());
        let repo_display = paths::contract_tilde(&self.repo_dir);

        let in_repo_count = self
            .local
            .as_ref()
            .map(|s| s.skills.iter().filter(|r| r.source == SourceKind::InRepo).count())
            .unwrap_or(0);
        let tier_count = |tier: &str| -> usize {
            self.local
                .as_ref()
                .map(|s| {
                    s.skills
                        .iter()
                        .filter(|r| r.source == SourceKind::InRepo && r.tier.as_deref() == Some(tier))
                        .count()
                })
                .unwrap_or(0)
        };
        let common_n = tier_count("common");
        let personal_n = tier_count("personal");
        let local_only_n = tier_count("local-only");
        let repo_skill_count = manifest.repo_skills.len();
        let enabled_ext_count = manifest.external.iter().filter(|e| e.enabled).count();

        // Real machines from [hosts.*] (skipping `default` fallback)
        let machines: Vec<_> = manifest
            .hosts
            .iter()
            .filter(|(k, _)| k.as_str() != "default")
            .collect();
        let online_peers = self.peers.iter().filter(|pr| pr.result.is_ok()).count();
        let total_machines = machines.len();

        // Collect all unique coding agents and mounted bots across hosts
        let agent_names: Vec<String> = manifest.agents.keys().cloned().collect();
        let mut bot_names: BTreeSet<String> = BTreeSet::new();
        for (_, hc) in &machines {
            for c in &hc.consumers {
                bot_names.insert(format!("{} ({})", c.name, c.kind));
            }
        }
        let runtime_count = agent_names.len() + bot_names.len();

        div()
            .id("overview-scroll")
            .flex_1()
            .w_full()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .px(px(32.0))
            .py(px(28.0))
            .child(
                div()
                    .w_full()
                    .max_w(px(1140.0))
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(28.0))
                    // Page header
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
                                            .child("Overview: How skilldeck Works"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(13.0))
                                            .text_color(p.muted)
                                            .child("End-to-end architecture from your Git skills repository to connected machines and local AI runtimes."),
                                    ),
                            )
                            .child(
                                div()
                                    .px(px(10.0))
                                    .py(px(5.0))
                                    .rounded(px(6.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .items_center()
                                    .gap(px(7.0))
                                    .child(div().w(px(7.0)).h(px(7.0)).rounded_full().bg(p.good))
                                    .child(
                                        div()
                                            .font_family(self.mono.clone())
                                            .text_size(px(11.5))
                                            .text_color(p.text)
                                            .child(format!("host: {local_host}")),
                                    ),
                            ),
                    )
                    // 3-Stage Sync Topology Diagram
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .gap(px(12.0))
                            // STAGE 1: Source of Truth
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(18.0))
                                    .rounded(px(10.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .gap(px(16.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(12.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(3.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(10.5))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(p.muted)
                                                            .child("STAGE 1"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(15.0))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(p.text)
                                                            .child("Source of Truth"),
                                                    ),
                                            )
                                            // Primary Git repo box
                                            .child(
                                                div()
                                                    .p(px(12.0))
                                                    .rounded(px(7.0))
                                                    .bg(p.canvas)
                                                    .border_1()
                                                    .border_color(p.border)
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(6.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(13.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(p.text)
                                                            .child("Git Skills Repo"),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(self.mono.clone())
                                                            .text_size(px(11.0))
                                                            .text_color(p.accent)
                                                            .child(repo_display),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(self.mono.clone())
                                                            .text_size(px(11.0))
                                                            .text_color(p.muted)
                                                            .child(format!(
                                                                "skills.toml + {in_repo_count} in-repo skills"
                                                            )),
                                                    ),
                                            )
                                            // In-repo Trust Tier breakdown
                                            .child(
                                                div()
                                                    .p(px(10.0))
                                                    .rounded(px(7.0))
                                                    .bg(p.canvas)
                                                    .border_1()
                                                    .border_color(p.border)
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(5.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(11.0))
                                                            .font_weight(FontWeight::MEDIUM)
                                                            .text_color(p.muted)
                                                            .child("In-Repo Trust Tiers"),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .child(div().font_family(self.mono.clone()).text_size(px(11.0)).text_color(p.good).child("skills/common/"))
                                                            .child(div().font_family(self.mono.clone()).text_size(px(11.0)).text_color(p.muted).child(format!("{common_n}"))),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .child(div().font_family(self.mono.clone()).text_size(px(11.0)).text_color(p.accent).child("skills/personal/"))
                                                            .child(div().font_family(self.mono.clone()).text_size(px(11.0)).text_color(p.muted).child(format!("{personal_n}"))),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .items_center()
                                                            .justify_between()
                                                            .child(div().font_family(self.mono.clone()).text_size(px(11.0)).text_color(p.warn).child("skills/local-only/"))
                                                            .child(div().font_family(self.mono.clone()).text_size(px(11.0)).text_color(p.muted).child(format!("{local_only_n}"))),
                                                    ),
                                            ),
                                    )
                                    // Upstream inputs footer
                                    .child(
                                        div()
                                            .pt(px(12.0))
                                            .border_t_1()
                                            .border_color(p.border)
                                            .flex()
                                            .flex_col()
                                            .gap(px(6.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.0))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(p.muted)
                                                    .child("Upstream Inputs"),
                                            )
                                            .child(
                                                div()
                                                    .id("ov-repo-skills-link")
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(6.0))
                                                    .bg(p.canvas)
                                                    .border_1()
                                                    .border_color(p.border)
                                                    .cursor_pointer()
                                                    .hover(|s| s.border_color(p.accent))
                                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                        v.nav_page = NavPage::Configuration;
                                                        v.config_section = ConfigSection::RepoSkills;
                                                        cx.notify();
                                                    }))
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(12.0))
                                                            .text_color(p.text)
                                                            .child("Repo-Linked Skills"),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(self.mono.clone())
                                                            .text_size(px(11.0))
                                                            .text_color(p.muted)
                                                            .child(format!("{repo_skill_count} git")),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .id("ov-ext-packs-link")
                                                    .px(px(10.0))
                                                    .py(px(6.0))
                                                    .rounded(px(6.0))
                                                    .bg(p.canvas)
                                                    .border_1()
                                                    .border_color(p.border)
                                                    .cursor_pointer()
                                                    .hover(|s| s.border_color(p.accent))
                                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                        v.nav_page = NavPage::Configuration;
                                                        v.config_section = ConfigSection::ExternalPacks;
                                                        cx.notify();
                                                    }))
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_size(px(12.0))
                                                            .text_color(p.text)
                                                            .child("External Packs"),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(self.mono.clone())
                                                            .text_size(px(11.0))
                                                            .text_color(p.muted)
                                                            .child(format!("{enabled_ext_count} npx")),
                                                    ),
                                            ),
                                    ),
                            )
                            // Connector 1 -> 2
                            .child(
                                div()
                                    .w(px(72.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(p.muted)
                                            .child("Git pull"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(p.subtle)
                                            .child("every 15m"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .text_color(p.accent)
                                            .child("───▶"),
                                    ),
                            )
                            // STAGE 2: Connected Machines
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(18.0))
                                    .rounded(px(10.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .gap(px(14.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(10.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(3.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(10.5))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(p.muted)
                                                            .child("STAGE 2"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(15.0))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(p.text)
                                                            .child("Connected Machines"),
                                                    ),
                                            )
                                            .children(machines.iter().map(|(hname, hcfg)| {
                                                let is_local = **hname == local_host;
                                                let has_ssh = hcfg.ssh.is_some();
                                                let is_restricted = !hcfg.tier_enabled("personal")
                                                    && !hcfg.tier_enabled("local-only");
                                                let dot_col = if is_local {
                                                    p.good
                                                } else if is_restricted {
                                                    p.warn
                                                } else {
                                                    p.accent
                                                };
                                                let tier_label = if hcfg.tiers.is_empty() {
                                                    "none".to_string()
                                                } else {
                                                    hcfg.tiers.join(" + ")
                                                };
                                                let tier_col = if is_restricted { p.warn } else { p.good };
                                                let hn_click = (*hname).clone();
                                                div()
                                                    .id(SharedString::from(format!("ov-m-{hname}")))
                                                    .p(px(10.0))
                                                    .rounded(px(7.0))
                                                    .bg(if is_local { alpha(p.good, 0.05) } else { p.canvas })
                                                    .border_1()
                                                    .border_color(if is_local { alpha(p.good, 0.45) } else { p.border })
                                                    .cursor_pointer()
                                                    .hover(|s| s.border_color(p.accent))
                                                    .on_click(cx.listener(move |v, _: &ClickEvent, _, cx| {
                                                        v.nav_page = NavPage::Configuration;
                                                        v.config_section = ConfigSection::Machines;
                                                        v.config_focus_host = Some(hn_click.clone());
                                                        cx.notify();
                                                    }))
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
                                                                    .gap(px(7.0))
                                                                    .child(
                                                                        div()
                                                                            .w(px(7.0))
                                                                            .h(px(7.0))
                                                                            .rounded_full()
                                                                            .bg(dot_col),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .text_size(px(13.0))
                                                                            .font_weight(FontWeight::MEDIUM)
                                                                            .text_color(p.text)
                                                                            .child((*hname).clone()),
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .font_family(self.mono.clone())
                                                                    .text_size(px(10.5))
                                                                    .text_color(p.subtle)
                                                                    .child(if is_local {
                                                                        "local"
                                                                    } else if has_ssh {
                                                                        "ssh"
                                                                    } else {
                                                                        "git"
                                                                    }),
                                                            ),
                                                    )
                                                    .child(
                                                        div().flex().child(
                                                            div()
                                                                .px(px(7.0))
                                                                .py(px(2.0))
                                                                .rounded(px(4.0))
                                                                .bg(alpha(tier_col, 0.12))
                                                                .border_1()
                                                                .border_color(alpha(tier_col, 0.3))
                                                                .font_family(self.mono.clone())
                                                                .text_size(px(10.5))
                                                                .text_color(tier_col)
                                                                .child(tier_label),
                                                        ),
                                                    )
                                            })),
                                    )
                                    .child(
                                        div()
                                            .pt(px(10.0))
                                            .border_t_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(8.0))
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(p.muted)
                                                    .child("Machines"),
                                            )
                                            .child(
                                                div()
                                                    .font_family(self.mono.clone())
                                                    .text_size(px(11.5))
                                                    .text_color(p.good)
                                                    .child(format!(
                                                        "{} total · {} live",
                                                        total_machines,
                                                        online_peers + 1
                                                    )),
                                            ),
                                    ),
                            )
                            // Connector 2 -> 3
                            .child(
                                div()
                                    .w(px(72.0))
                                    .flex_shrink_0()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(4.0))
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(p.muted)
                                            .child("Symlinks"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.0))
                                            .text_color(p.subtle)
                                            .child("or Mount"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(15.0))
                                            .text_color(p.accent)
                                            .child("───▶"),
                                    ),
                            )
                            // STAGE 3: Local AI Runtimes
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .p(px(18.0))
                                    .rounded(px(10.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .gap(px(14.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(12.0))
                                            .child(
                                                div()
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(3.0))
                                                    .child(
                                                        div()
                                                            .text_size(px(10.5))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(p.muted)
                                                            .child("STAGE 3"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(15.0))
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(p.text)
                                                            .child("Local AI Runtimes"),
                                                    ),
                                            )
                                            // Coding Agents card
                                            .child(
                                                div()
                                                    .p(px(12.0))
                                                    .rounded(px(7.0))
                                                    .bg(p.canvas)
                                                    .border_1()
                                                    .border_color(p.border)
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
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(p.text)
                                                                    .child("Coding Agents"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .font_family(self.mono.clone())
                                                                    .text_size(px(10.5))
                                                                    .text_color(p.accent)
                                                                    .child("via symlinks"),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_wrap()
                                                            .gap(px(6.0))
                                                            .children(agent_names.iter().map(|a| {
                                                                div()
                                                                    .px(px(8.0))
                                                                    .py(px(3.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(p.card)
                                                                    .border_1()
                                                                    .border_color(p.border)
                                                                    .font_family(self.mono.clone())
                                                                    .text_size(px(11.0))
                                                                    .text_color(p.text)
                                                                    .child(a.clone())
                                                            })),
                                                    ),
                                            )
                                            // Bot Services card
                                            .child(
                                                div()
                                                    .p(px(12.0))
                                                    .rounded(px(7.0))
                                                    .bg(p.canvas)
                                                    .border_1()
                                                    .border_color(p.border)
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
                                                                    .font_weight(FontWeight::MEDIUM)
                                                                    .text_color(p.text)
                                                                    .child("Bot Services"),
                                                            )
                                                            .child(
                                                                div()
                                                                    .font_family(self.mono.clone())
                                                                    .text_size(px(10.5))
                                                                    .text_color(p.warn)
                                                                    .child("mounted folders"),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_wrap()
                                                            .gap(px(6.0))
                                                            .children(if bot_names.is_empty() {
                                                                vec![
                                                                    div()
                                                                        .text_size(px(11.5))
                                                                        .text_color(p.subtle)
                                                                        .child("None configured")
                                                                        .into_any_element(),
                                                                ]
                                                            } else {
                                                                bot_names
                                                                    .iter()
                                                                    .map(|b| {
                                                                        div()
                                                                            .px(px(8.0))
                                                                            .py(px(3.0))
                                                                            .rounded(px(4.0))
                                                                            .bg(p.card)
                                                                            .border_1()
                                                                            .border_color(p.border)
                                                                            .font_family(self.mono.clone())
                                                                            .text_size(px(11.0))
                                                                            .text_color(p.text)
                                                                            .child(b.clone())
                                                                            .into_any_element()
                                                                    })
                                                                    .collect()
                                                            }),
                                                    ),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .pt(px(10.0))
                                            .border_t_1()
                                            .border_color(p.border)
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(11.5))
                                                    .text_color(p.muted)
                                                    .child("Active targets"),
                                            )
                                            .child(
                                                div()
                                                    .font_family(self.mono.clone())
                                                    .text_size(px(11.5))
                                                    .text_color(p.text)
                                                    .child(format!("{runtime_count} runtimes")),
                                            ),
                                    ),
                            ),
                    )
                    // Key Concepts 2x2 Section
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(12.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .text_size(px(16.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child("Key Concepts"),
                                    )
                                    .child(
                                        div()
                                            .font_family(self.mono.clone())
                                            .text_size(px(11.5))
                                            .text_color(p.subtle)
                                            .child("4 core primitives · see CONCEPTS.md"),
                                    ),
                            )
                            // Row 1
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .gap(px(14.0))
                                    .child(self.concept_card(
                                        "Skills & Sources",
                                        "Every skill is a folder containing SKILL.md. Keep personal skills inside your skills repo (in-repo), link project-specific skills from other Git repos ([[repo_skills]]) without duplicating them, or declare 3rd-party packs ([[external]]) — all unified in skills.toml.",
                                        "Editable in Configuration → Repo-Linked Skills & External Packs",
                                        p,
                                    ))
                                    .child(self.concept_card(
                                        "Trust Tiers",
                                        "Not every machine should receive every skill. Tiers (common, personal, local-only) separate portable work skills from private or macOS-only tools. Headless servers can be scoped to common-only so personal workflows never reach shared infrastructure.",
                                        "Editable per machine in Configuration → Machines & Rules",
                                        p,
                                    )),
                            )
                            // Row 2
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .flex()
                                    .gap(px(14.0))
                                    .child(self.concept_card(
                                        "How Machines Sync",
                                        "Machines never push files directly to each other. Git is the single source of truth: edit on any machine, commit & push, and every other machine pulls on its 15-minute timer (launchd / systemd / cron). SSH is used on-demand only to inspect live peer status.",
                                        "Run Sync Now in the sidebar, or inspect peers in Skills → By Machine",
                                        p,
                                    ))
                                    .child(self.concept_card(
                                        "Coding Agents vs Mounted Bots",
                                        "Interactive coding agents (Claude, Codex, Gemini, Grok) read skills via symlinks created by skilldeck sync. Containerized or strict bots (OpenClaw, Hermes) reject symlinks and instead mount the real tier folders directly via extraDirs / external_dirs.",
                                        "Toggle coding agents per machine in Configuration → Machines & Rules",
                                        p,
                                    )),
                            ),
                    ),
            )
            .into_any_element()
    }

    fn concept_card(&self, title: &str, body: &str, hint: &str, p: Palette) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .p(px(18.0))
            .rounded(px(10.0))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .w_full()
                            .text_size(px(14.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(title.to_string()),
                    )
                    .child(
                        div()
                            .w_full()
                            .text_size(px(12.5))
                            .line_height(px(19.0))
                            .text_color(p.muted)
                            .child(body.to_string()),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(alpha(p.border, 0.7))
                    .text_size(px(11.5))
                    .text_color(p.accent)
                    .child(hint.to_string()),
            )
    }
}
