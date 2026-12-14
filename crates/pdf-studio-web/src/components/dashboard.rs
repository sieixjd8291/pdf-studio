//! Clean Tool-Launcher Dashboard displaying the 5 studio modes.
//! All LaTeX project & folder management lives inside LaTeX Studio.

use crate::icons::{Icon, IconKind};
use leptos::prelude::*;
use pdf_studio_core::types::AppMode;

#[component]
pub fn Dashboard(on_change_mode: Callback<AppMode>) -> impl IntoView {
    let mode_cards = [
        (
            AppMode::BookMapper,
            IconKind::BookOpen,
            "Chapter mapper",
            "Find chapters and page ranges in any book PDF, then split it into per-chapter files.",
            1,
        ),
        (
            AppMode::QuestionExtractor,
            IconKind::Scissors,
            "Question extractor",
            "Detect numbered questions in a PDF, crop them out, and export as JPG, PNG, PDF or ZIP.",
            3,
        ),
        (
            AppMode::LatexStudio,
            IconKind::FileCode2,
            "LaTeX studio",
            "Organize LaTeX projects and folders, edit multi-file documents, and compile to PDF.",
            8,
        ),
        (
            AppMode::CamScanner,
            IconKind::Camera,
            "Cam scanner",
            "Capture pages with your camera or photos, enhance them with scanner filters, and export as PDF or images.",
            4,
        ),
        (
            AppMode::AssignmentMaker,
            IconKind::PenLine,
            "Assignment maker",
            "Turn typed text into realistic handwriting on notebook paper or your own photo, then export as PDF or images.",
            6,
        ),
        (
            AppMode::Whiteboard,
            IconKind::NotebookPen,
            "Whiteboard & notebook",
            "Infinite hand-drawn whiteboard with multi-page notebooks, diagrams, freehand sketching, and PNG/SVG/PDF export.",
            2,
        ),
    ];

    view! {
        <div class="projects-page animate-fadeIn">
            <div class="projects-layout">
                <div class="projects-main">
                    <header class="projects-main-head">
                        <div class="projects-title-row">
                            <div>
                                <h1 class="projects-title">"Choose a tool"</h1>
                                <span class="projects-title-meta">
                                    "Pick a workspace mode to get started."
                                </span>
                            </div>
                        </div>
                    </header>

                    <section class="dashboard-cards" aria-label="Tools">
                        {mode_cards.into_iter().map(|(mode, icon, title, desc, tint)| view! {
                            <button
                                type="button"
                                class="dashboard-card"
                                on:click=move |_| on_change_mode.run(mode)
                            >
                                <span class=format!("dashboard-card-icon ch-tint-{tint}")>
                                    <Icon kind=icon size=20 />
                                </span>
                                <span class="dashboard-card-body">
                                    <span class="dashboard-card-title">
                                        {title}
                                        <Icon kind=IconKind::ArrowRight size=15 />
                                    </span>
                                    <span class="dashboard-card-desc">{desc}</span>
                                </span>
                            </button>
                        }).collect_view()}
                    </section>
                </div>
            </div>
        </div>
    }
}
