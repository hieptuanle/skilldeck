//! Screen 2: Skills Inventory Matrix (By Agent / By Machine pivot) + Skill Inspector.

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use gpui::{ClickEvent, Context, FontWeight, SharedString, div, prelude::*, px};

use skilldeck_core::paths;
use skilldeck_core::scanner::{CellStatus, HostSnapshot, SkillRecord, SourceKind};

use crate::theme::{Palette, alpha};
use crate::{SkilldeckView, SkillsPivot, SourceFilter};

const SKILL_COL_W: f32 = 224.0;
const COUNT_COL_W: f32 = 56.0;
const DOT_COL_W: f32 = 66.0;
const HOST_COL_W: f32 = 132.0;

impl SkilldeckView {
    pub(crate) fn render_skills_page(&self, p: Palette, cx: &mut Context<Self>) -> impl IntoElement {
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

        let total = snap.skills.len();
        let filtered = self.filtered_skills(snap);
        let pivot = self.skills_pivot;

        let selected_record = self.selected_skill.as_deref().and_then(|name| {
            snap.skills.iter().find(|r| r.name == name).cloned()
        });

        let mut src_counts: BTreeMap<SourceKind, usize> = BTreeMap::new();
        for s in &snap.skills {
            *src_counts.entry(s.source.clone()).or_insert(0) += 1;
        }

        div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_row()
            // Left: Page header + filter toolbar + clean matrix table
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .h_full()
                    .flex()
                    .flex_col()
                    // Header with inner pivot (By Agent | By Machine)
                    .child(
                        div()
                            .px(px(24.0))
                            .pt(px(20.0))
                            .pb(px(14.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .text_size(px(20.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.text)
                                            .child("Skills"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(p.muted)
                                            .child(format!(
                                                "{} shown of {} discovered on {}",
                                                filtered.len(),
                                                total,
                                                snap.host
                                            )),
                                    ),
                            )
                            // Table view pivot (strictly scoped to the Skills table!)
                            .child(
                                div()
                                    .flex()
                                    .p(px(3.0))
                                    .rounded(px(7.0))
                                    .bg(p.sidebar)
                                    .border_1()
                                    .border_color(p.border)
                                    .child(
                                        div()
                                            .id("pivot-agent")
                                            .px(px(12.0))
                                            .py(px(5.0))
                                            .rounded(px(5.0))
                                            .cursor_pointer()
                                            .bg(if pivot == SkillsPivot::ByAgent {
                                                p.surface_hover
                                            } else {
                                                alpha(p.canvas, 0.0)
                                            })
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if pivot == SkillsPivot::ByAgent {
                                                p.text
                                            } else {
                                                p.muted
                                            })
                                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                v.skills_pivot = SkillsPivot::ByAgent;
                                                cx.notify();
                                            }))
                                            .child("By Agent"),
                                    )
                                    .child(
                                        div()
                                            .id("pivot-machine")
                                            .px(px(12.0))
                                            .py(px(5.0))
                                            .rounded(px(5.0))
                                            .cursor_pointer()
                                            .bg(if pivot == SkillsPivot::ByMachine {
                                                p.surface_hover
                                            } else {
                                                alpha(p.canvas, 0.0)
                                            })
                                            .text_size(px(12.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if pivot == SkillsPivot::ByMachine {
                                                p.text
                                            } else {
                                                p.muted
                                            })
                                            .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                                v.skills_pivot = SkillsPivot::ByMachine;
                                                v.refresh(cx);
                                            }))
                                            .child("By Machine"),
                                    ),
                            ),
                    )
                    // Single restrained filter toolbar
                    .child(
                        div()
                            .px(px(24.0))
                            .pb(px(14.0))
                            .border_b_1()
                            .border_color(p.border)
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(10.0))
                            // Search field
                            .child(
                                div()
                                    .id("skills-search")
                                    .w(px(230.0))
                                    .px(px(10.0))
                                    .py(px(6.0))
                                    .rounded(px(6.0))
                                    .bg(p.sidebar)
                                    .border_1()
                                    .border_color(if self.search_active {
                                        p.accent
                                    } else {
                                        p.border
                                    })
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
                                            .text_size(px(12.5))
                                            .text_color(if self.search.is_empty() {
                                                p.subtle
                                            } else {
                                                p.text
                                            })
                                            .child(if self.search.is_empty() {
                                                "Search skills…".to_string()
                                            } else {
                                                self.search.clone()
                                            }),
                                    )
                                    .when(!self.search.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .id("skills-search-clear")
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
                            // Restrained source pills
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(px(4.0))
                                    .children(
                                        [
                                            (SourceFilter::All, total),
                                            (
                                                SourceFilter::InRepo,
                                                *src_counts.get(&SourceKind::InRepo).unwrap_or(&0),
                                            ),
                                            (
                                                SourceFilter::RepoManifest,
                                                *src_counts
                                                    .get(&SourceKind::RepoManifest)
                                                    .unwrap_or(&0),
                                            ),
                                            (
                                                SourceFilter::External,
                                                *src_counts.get(&SourceKind::External).unwrap_or(&0),
                                            ),
                                            (
                                                SourceFilter::LinkedRepo,
                                                *src_counts
                                                    .get(&SourceKind::LinkedRepo)
                                                    .unwrap_or(&0),
                                            ),
                                            (
                                                SourceFilter::Local,
                                                *src_counts.get(&SourceKind::Local).unwrap_or(&0),
                                            ),
                                        ]
                                        .into_iter()
                                        .map(|(sf, cnt)| {
                                            let active = self.source_filter == sf;
                                            div()
                                                .id(SharedString::from(format!("sf-{}", sf.label())))
                                                .px(px(9.0))
                                                .py(px(5.0))
                                                .rounded(px(5.0))
                                                .cursor_pointer()
                                                .bg(if active {
                                                    p.surface_hover
                                                } else {
                                                    alpha(p.canvas, 0.0)
                                                })
                                                .hover(|s| s.bg(p.surface_hover))
                                                .text_size(px(12.0))
                                                .font_weight(if active {
                                                    FontWeight::MEDIUM
                                                } else {
                                                    FontWeight::NORMAL
                                                })
                                                .text_color(if active { p.text } else { p.muted })
                                                .on_click(cx.listener(
                                                    move |v, _: &ClickEvent, _, cx| {
                                                        v.source_filter = sf;
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(if sf == SourceFilter::All {
                                                    "All".to_string()
                                                } else {
                                                    format!("{} ({cnt})", sf.label())
                                                })
                                        }),
                                    ),
                            )
                            // Issues Only toggle
                            .child(
                                div()
                                    .id("toggle-issues-only")
                                    .ml_auto()
                                    .px(px(9.0))
                                    .py(px(5.0))
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(if self.issues_only {
                                        alpha(p.warn, 0.16)
                                    } else {
                                        alpha(p.canvas, 0.0)
                                    })
                                    .border_1()
                                    .border_color(if self.issues_only {
                                        alpha(p.warn, 0.4)
                                    } else {
                                        p.border
                                    })
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                        v.issues_only = !v.issues_only;
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w(px(7.0))
                                            .h(px(7.0))
                                            .rounded_full()
                                            .bg(if self.issues_only { p.warn } else { p.subtle }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.0))
                                            .text_color(if self.issues_only { p.warn } else { p.muted })
                                            .child("Issues Only"),
                                    ),
                            ),
                    )
                    // Matrix Table
                    .child(match pivot {
                        SkillsPivot::ByAgent => self.render_agent_table(snap, &filtered, p, cx).into_any_element(),
                        SkillsPivot::ByMachine => self.render_machine_table(snap, &filtered, p, cx).into_any_element(),
                    }),
            )
            // Right: Skill Inspector Drawer (360px) when a skill is selected
            .when_some(selected_record, |el, rec| {
                el.child(self.render_skill_inspector(&rec, p, cx))
            })
            .into_any_element()
    }

    fn render_dot(&self, status: &CellStatus, p: Palette) -> impl IntoElement + use<> {
        match status {
            CellStatus::Linked | CellStatus::LinkedOther | CellStatus::RealDir => div()
                .w(px(8.0))
                .h(px(8.0))
                .rounded_full()
                .bg(p.good)
                .into_any_element(),
            CellStatus::Missing | CellStatus::Conflict => div()
                .w(px(8.0))
                .h(px(8.0))
                .rounded_full()
                .bg(p.warn)
                .into_any_element(),
            CellStatus::Broken => div()
                .w(px(8.0))
                .h(px(8.0))
                .rounded_full()
                .bg(p.bad)
                .into_any_element(),
            CellStatus::NotInTier | CellStatus::Absent => div()
                .text_size(px(12.0))
                .text_color(alpha(p.subtle, 0.7))
                .child("—")
                .into_any_element(),
        }
    }

    fn render_agent_table(
        &self,
        snap: &HostSnapshot,
        skills: &[&SkillRecord],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let agent_cols = snap.agent_columns.clone();
        let consumer_cols = snap.consumer_columns.clone();
        let total_cols = agent_cols.len() + consumer_cols.len();

        div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            // Column header
            .child(
                div()
                    .px(px(24.0))
                    .py(px(9.0))
                    .bg(p.sidebar)
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w(px(SKILL_COL_W))
                            .flex_shrink_0()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child("SKILL NAME"),
                    )
                    .child(
                        div()
                            .w(px(COUNT_COL_W))
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child("ACTIVE"),
                    )
                    .children(agent_cols.iter().map(|col| {
                        div()
                            .w(px(DOT_COL_W))
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child(col.to_uppercase())
                    }))
                    .children(consumer_cols.iter().map(|col| {
                        div()
                            .w(px(DOT_COL_W))
                            .flex_shrink_0()
                            .flex()
                            .justify_center()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.accent)
                            .child(col.to_uppercase())
                    })),
            )
            // Rows
            .child(
                div()
                    .id("skills-agent-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .children(skills.iter().map(|skill| {
                        let is_selected = self.selected_skill.as_deref() == Some(&skill.name);
                        let sname = skill.name.clone();
                        let active_cnt = skill
                            .cells
                            .values()
                            .chain(skill.consumers.values())
                            .filter(|c| c.status.is_present())
                            .count();
                        let subtitle = match &skill.tier {
                            Some(t) => format!("{} · {}", skill.source.label(), t),
                            None => skill.source.label().to_string(),
                        };

                        div()
                            .id(SharedString::from(format!("srow-{}", skill.name)))
                            .px(px(24.0))
                            .py(px(10.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.55))
                            .bg(if is_selected {
                                alpha(p.accent, 0.12)
                            } else {
                                p.canvas
                            })
                            .hover(|s| {
                                s.bg(if is_selected {
                                    alpha(p.accent, 0.16)
                                } else {
                                    p.card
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
                                    .overflow_hidden()
                                    .pr(px(12.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if is_selected { p.accent } else { p.text })
                                            .child(skill.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_size(px(11.5))
                                            .text_color(p.subtle)
                                            .child(subtitle),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(COUNT_COL_W))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_center()
                                    .font_family(self.mono.clone())
                                    .text_size(px(11.5))
                                    .text_color(p.muted)
                                    .child(format!("{active_cnt}/{total_cols}")),
                            )
                            .children(agent_cols.iter().map(|col| {
                                let st = skill
                                    .cells
                                    .get(col)
                                    .map(|c| &c.status)
                                    .unwrap_or(&CellStatus::Absent);
                                div()
                                    .w(px(DOT_COL_W))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_center()
                                    .child(self.render_dot(st, p))
                            }))
                            .children(consumer_cols.iter().map(|col| {
                                let st = skill
                                    .consumers
                                    .get(col)
                                    .map(|c| &c.status)
                                    .unwrap_or(&CellStatus::Absent);
                                div()
                                    .w(px(DOT_COL_W))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_center()
                                    .child(self.render_dot(st, p))
                            }))
                    })),
            )
    }

    fn render_machine_table(
        &self,
        snap: &HostSnapshot,
        skills: &[&SkillRecord],
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let mut hosts: Vec<(String, Option<&HostSnapshot>, Option<&str>)> =
            vec![(snap.host.clone(), Some(snap), None)];
        for peer in &self.peers {
            match &peer.result {
                Ok(ps) => hosts.push((peer.name.clone(), Some(ps), None)),
                Err(e) => hosts.push((peer.name.clone(), None, Some(e.as_str()))),
            }
        }

        let mut rows: BTreeSet<String> = skills.iter().map(|s| s.name.clone()).collect();
        if self.source_filter == SourceFilter::All && !self.issues_only && self.search.trim().is_empty()
        {
            for (_, hs, _) in &hosts {
                if let Some(h) = hs {
                    for sk in &h.skills {
                        rows.insert(sk.name.clone());
                    }
                }
            }
        }

        div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(24.0))
                    .py(px(9.0))
                    .bg(p.sidebar)
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .w(px(SKILL_COL_W))
                            .flex_shrink_0()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child("SKILL NAME"),
                    )
                    .children(hosts.iter().map(|(hname, hs, err)| {
                        div()
                            .w(px(HOST_COL_W))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if err.is_some() { p.warn } else { p.text })
                                    .child(hname.clone()),
                            )
                            .child(
                                div()
                                    .font_family(self.mono.clone())
                                    .text_size(px(10.0))
                                    .text_color(p.subtle)
                                    .child(if let Some(h) = hs {
                                        format!("{} skills", h.skills.len())
                                    } else {
                                        "offline / no bin".to_string()
                                    }),
                            )
                    })),
            )
            .child(
                div()
                    .id("skills-machine-scroll")
                    .flex_1()
                    .overflow_y_scroll()
                    .children(rows.into_iter().map(|sname| {
                        let local_rec = snap.skills.iter().find(|r| r.name == sname);
                        let is_selected = self.selected_skill.as_deref() == Some(&sname);
                        let click_name = sname.clone();
                        let subtitle = local_rec
                            .map(|r| match &r.tier {
                                Some(t) => format!("{} · {}", r.source.label(), t),
                                None => r.source.label().to_string(),
                            })
                            .unwrap_or_else(|| "remote".to_string());

                        div()
                            .id(SharedString::from(format!("mrow-{sname}")))
                            .px(px(24.0))
                            .py(px(10.0))
                            .border_b_1()
                            .border_color(alpha(p.border, 0.55))
                            .bg(if is_selected {
                                alpha(p.accent, 0.12)
                            } else {
                                p.canvas
                            })
                            .hover(|s| s.bg(p.card))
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
                                    .overflow_hidden()
                                    .pr(px(12.0))
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.0))
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_size(px(13.0))
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(if is_selected { p.accent } else { p.text })
                                            .child(sname.clone()),
                                    )
                                    .child(
                                        div()
                                            .w_full()
                                            .truncate()
                                            .text_size(px(11.5))
                                            .text_color(p.subtle)
                                            .child(subtitle),
                                    ),
                            )
                            .children(hosts.iter().map(|(_, hs, _)| {
                                div()
                                    .w(px(HOST_COL_W))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_center()
                                    .child(match hs {
                                        None => div()
                                            .text_size(px(11.5))
                                            .text_color(p.subtle)
                                            .child("offline")
                                            .into_any_element(),
                                        Some(h) => {
                                            if let Some(rec) =
                                                h.skills.iter().find(|r| r.name == sname)
                                            {
                                                let (st, label) = summarize_host_cell(rec);
                                                let col = p.tone(st.tone());
                                                if matches!(st, CellStatus::Absent | CellStatus::NotInTier) {
                                                    div()
                                                        .text_size(px(12.0))
                                                        .text_color(p.subtle)
                                                        .child("—")
                                                        .into_any_element()
                                                } else {
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(6.0))
                                                        .child(
                                                            div()
                                                                .w(px(7.0))
                                                                .h(px(7.0))
                                                                .rounded_full()
                                                                .bg(col),
                                                        )
                                                        .child(
                                                            div()
                                                                .font_family(self.mono.clone())
                                                                .text_size(px(11.5))
                                                                .text_color(p.text)
                                                                .child(label),
                                                        )
                                                        .into_any_element()
                                                }
                                            } else {
                                                div()
                                                    .text_size(px(12.0))
                                                    .text_color(p.subtle)
                                                    .child("—")
                                                    .into_any_element()
                                            }
                                        }
                                    })
                            }))
                    })),
            )
    }

    fn render_skill_inspector(
        &self,
        skill: &SkillRecord,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let skill_md_path = skill
            .canonical_path
            .as_deref()
            .map(|c| paths::expand_tilde(c).join("SKILL.md"));

        div()
            .w(px(360.0))
            .flex_shrink_0()
            .overflow_hidden()
            .h_full()
            .flex()
            .flex_col()
            .bg(p.sidebar)
            .border_l_1()
            .border_color(p.border)
            // Inspector header
            .child(
                div()
                    .px(px(18.0))
                    .py(px(14.0))
                    .border_b_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.muted)
                            .child("SKILL INSPECTOR"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .when_some(skill_md_path, |el, md_p| {
                                el.child(
                                    div()
                                        .id("insp-open-md")
                                        .px(px(9.0))
                                        .py(px(4.0))
                                        .rounded(px(5.0))
                                        .bg(p.card)
                                        .border_1()
                                        .border_color(p.border)
                                        .cursor_pointer()
                                        .hover(|s| s.bg(p.surface_hover))
                                        .text_size(px(11.5))
                                        .text_color(p.text)
                                        .on_click(move |_: &ClickEvent, _, _| {
                                            #[cfg(target_os = "macos")]
                                            let _ = Command::new("open").arg(&md_p).spawn();
                                            #[cfg(not(target_os = "macos"))]
                                            let _ = Command::new("xdg-open").arg(&md_p).spawn();
                                        })
                                        .child("Open SKILL.md"),
                                )
                            })
                            .child(
                                div()
                                    .id("insp-close")
                                    .px(px(6.0))
                                    .py(px(3.0))
                                    .rounded(px(4.0))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(p.surface_hover))
                                    .text_size(px(12.0))
                                    .text_color(p.muted)
                                    .on_click(cx.listener(|v, _: &ClickEvent, _, cx| {
                                        v.selected_skill = None;
                                        cx.notify();
                                    }))
                                    .child("✕"),
                            ),
                    ),
            )
            // Inspector body
            .child(
                div()
                    .id("insp-body-scroll")
                    .flex_1()
                    .w_full()
                    .min_w_0()
                    .overflow_y_scroll()
                    .p(px(18.0))
                    .flex()
                    .flex_col()
                    .gap(px(18.0))
                    // Title + description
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
                                    .min_w_0()
                                    .text_size(px(17.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(skill.name.clone()),
                            )
                            .when(!skill.description.is_empty(), |el| {
                                el.child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .text_size(px(12.5))
                                        .line_height(px(19.0))
                                        .text_color(p.muted)
                                        .child(skill.description.clone()),
                                )
                            }),
                    )
                    // Origin & Resolved Path
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.subtle)
                                    .child("ORIGIN & RESOLVED PATH"),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .p(px(10.0))
                                    .rounded(px(6.0))
                                    .bg(p.canvas)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.0))
                                    .when_some(skill.origin.clone(), |el, o| {
                                        el.child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .text_size(px(11.5))
                                                .text_color(p.muted)
                                                .child(o),
                                        )
                                    })
                                    .when_some(skill.canonical_path.clone(), |el, cp| {
                                        el.child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .font_family(self.mono.clone())
                                                .text_size(px(11.0))
                                                .text_color(p.text)
                                                .child(cp),
                                        )
                                    }),
                            ),
                    )
                    // Per-Agent Links (grouped list with 1px dividers)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .child(
                                div()
                                    .text_size(px(10.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.subtle)
                                    .child("PER-AGENT LINKS"),
                            )
                            .child(
                                div()
                                    .rounded(px(6.0))
                                    .bg(p.card)
                                    .border_1()
                                    .border_color(p.border)
                                    .flex()
                                    .flex_col()
                                    .children(skill.cells.iter().map(|(agent, cell)| {
                                        let col = p.tone(cell.status.tone());
                                        div()
                                            .px(px(12.0))
                                            .py(px(8.0))
                                            .border_b_1()
                                            .border_color(alpha(p.border, 0.5))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .text_size(px(12.5))
                                                    .text_color(p.text)
                                                    .child(agent.clone()),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(6.0))
                                                    .when(
                                                        !matches!(
                                                            cell.status,
                                                            CellStatus::Absent | CellStatus::NotInTier
                                                        ),
                                                        |el| {
                                                            el.child(
                                                                div()
                                                                    .w(px(6.0))
                                                                    .h(px(6.0))
                                                                    .rounded_full()
                                                                    .bg(col),
                                                            )
                                                        },
                                                    )
                                                    .child(
                                                        div()
                                                            .text_size(px(11.5))
                                                            .text_color(if matches!(
                                                                cell.status,
                                                                CellStatus::Absent | CellStatus::NotInTier
                                                            ) {
                                                                p.subtle
                                                            } else {
                                                                col
                                                            })
                                                            .child(cell.status.label()),
                                                    ),
                                            )
                                    })),
                            ),
                    )
                    // Markdown Preview
                    .when(!skill.preview.is_empty(), |el| {
                        el.child(
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(6.0))
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.subtle)
                                        .child("MARKDOWN PREVIEW"),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .p(px(12.0))
                                        .rounded(px(6.0))
                                        .bg(p.canvas)
                                        .border_1()
                                        .border_color(p.border)
                                        .font_family(self.mono.clone())
                                        .text_size(px(11.0))
                                        .line_height(px(16.5))
                                        .text_color(p.muted)
                                        .child(skill.preview.clone()),
                                ),
                        )
                    }),
            )
    }
}

fn summarize_host_cell(rec: &SkillRecord) -> (CellStatus, String) {
    let total_agents = rec.cells.len();
    let present_agents = rec.cells.values().filter(|c| c.status.is_present()).count();
    let any_broken = rec
        .cells
        .values()
        .chain(rec.consumers.values())
        .any(|c| c.status == CellStatus::Broken);
    if any_broken {
        return (CellStatus::Broken, "broken".to_string());
    }
    if rec.has_issue() {
        return (
            CellStatus::Missing,
            format!("{present_agents}/{total_agents} warn"),
        );
    }
    if total_agents > 0 && present_agents > 0 {
        return (CellStatus::Linked, format!("{present_agents}/{total_agents}"));
    }
    let bots: Vec<&str> = rec
        .consumers
        .iter()
        .filter(|(_, c)| c.status.is_present())
        .map(|(n, _)| n.as_str())
        .collect();
    if !bots.is_empty() {
        return (CellStatus::Linked, bots.join(", "));
    }
    if rec.cells.values().all(|c| c.status == CellStatus::NotInTier)
        && rec.consumers.values().all(|c| c.status == CellStatus::NotInTier)
    {
        return (CellStatus::NotInTier, "—".to_string());
    }
    (CellStatus::Absent, "—".to_string())
}
